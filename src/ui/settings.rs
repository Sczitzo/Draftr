//! Pure-Rust native egui Settings page (Power Workbench with border-inline titled panels)
//! and interactive Hotkey Picker modal.

use crate::app_tone::TonePreset;
use crate::models::{self, CLEANUP_CATALOG, PARAKEET_ID, SPEECH_CATALOG};
use crate::storage::{Destination, Hotkey, PromptProvider, PromptTarget, SpeechChoice, Style};
use crate::theme::{blend, LayoutId, Palette, ThemeId};
use crate::ui::widgets;
use crate::ui::{HotkeyModalState, SettingsSection, SettingsUiState, UiAction, UiView};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, ComboBox, CornerRadius, Event, FontFamily, FontId,
    Frame, Id, Key, Layout, Margin, Modifiers, Order, ProgressBar, RichText, Sense, Slider,
    Stroke, StrokeKind, TextEdit, Ui,
};

const WORKBENCH_TWO_COL_MIN_W: f32 = 680.0;
const DEFAULT_MIC_LABEL: &str = "Use Windows default microphone";
pub const SNIPPET_TRIGGER_ID: &str = "settings_snippet_trigger";
pub const SNIPPET_EXPANSION_ID: &str = "settings_snippet_expansion";

/// Render the Power Workbench Settings screen with border-inline titled cards.
pub fn render_settings(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let query = state.filter.trim().to_ascii_lowercase();
    let matching: Vec<SettingsSection> = SettingsSection::ALL
        .into_iter()
        .filter(|&sec| section_matches(sec, &query))
        .collect();

    if !query.is_empty() && !matching.is_empty() && !matching.contains(&state.section) {
        state.section = matching[0];
    }

    let avail_w = ui.available_width().max(220.0);

    // Row 1: Settings title + search filter (skip duplicate heading in Compact top bar)
    if avail_w >= 520.0 {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Settings")
                    .font(FontId::new(20.0, FontFamily::Name("humanist".into())))
                    .color(p.fg),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                render_filter_box(ui, p, &mut state.filter, 236.0);
            });
        });
    } else {
        if view.settings.layout != crate::theme::LayoutId::Compact {
            ui.label(
                RichText::new("Settings")
                    .font(FontId::new(19.0, FontFamily::Name("humanist".into())))
                    .color(p.fg),
            );
            ui.add_space(6.0);
        }
        render_filter_box(ui, p, &mut state.filter, avail_w);
    }

    ui.add_space(10.0);

    // Row 2: 6-tab switcher (horizontal hardware rocker on Desk, balanced 3x2 grid on Compact)
    if avail_w >= 560.0 {
        Frame::default()
            .fill(p.bg)
            .stroke(Stroke::new(1.0_f32, p.line_soft()))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(4))
            .show(ui, |ui| {
                ui.set_width((avail_w - 10.0).max(200.0));
                let gap = 4.0_f32;
                let n = SettingsSection::ALL.len() as f32;
                let tab_w = ((ui.available_width() - gap * (n - 1.0)) / n).floor().max(64.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for sec in SettingsSection::ALL {
                        let is_match = query.is_empty() || matching.contains(&sec);
                        let is_active = state.section == sec && !matching.is_empty();
                        if render_workbench_tab(
                            ui,
                            p,
                            sec,
                            tab_w,
                            is_active,
                            is_match,
                            !query.is_empty(),
                        ) {
                            state.section = sec;
                        }
                    }
                });
            });
    } else {
        let gap = 6.0_f32;
        let col_w = ((avail_w - gap * 2.0) / 3.0).floor().max(64.0);
        for row in SettingsSection::ALL.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &sec in row {
                    let is_match = query.is_empty() || matching.contains(&sec);
                    let is_active = state.section == sec && !matching.is_empty();
                    if render_workbench_tab(
                        ui,
                        p,
                        sec,
                        col_w,
                        is_active,
                        is_match,
                        !query.is_empty(),
                    ) {
                        state.section = sec;
                    }
                }
            });
            ui.add_space(gap);
        }
    }

    ui.add_space(10.0);

    // Row 3: Clickable 4-chip Active Setup Strip
    render_setup_strip(ui, p, view, state, avail_w);

    ui.add_space(10.0);
    render_section_content(ui, p, view, state, &query, &matching, actions);
    ui.add_space(16.0);
}

fn section_matches(section: SettingsSection, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    let label = section.label().to_ascii_lowercase();
    let keywords = section.keywords().to_ascii_lowercase();
    query_lower
        .split_whitespace()
        .all(|tok| label.contains(tok) || keywords.contains(tok))
}

fn render_filter_box(ui: &mut Ui, p: &Palette, filter: &mut String, width: f32) {
    let has_text = !filter.is_empty();
    Frame::default()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(100.0));
            ui.horizontal(|ui| {
                let (icon_r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                widgets::draw_icon(ui.painter(), icon_r, widgets::Icon::Search, p.muted);
                let input_w = (ui.available_width() - if has_text { 22.0 } else { 2.0 }).max(60.0);
                ui.add(
                    TextEdit::singleline(filter)
                        .frame(false)
                        .hint_text(RichText::new("Filter settings…").color(p.faint))
                        .desired_width(input_w),
                );
                if has_text {
                    let clear = egui::Button::new(RichText::new("×").size(14.0).color(p.muted))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .min_size(vec2(18.0, 18.0));
                    if ui
                        .add(clear)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Clear filter")
                        .clicked()
                    {
                        filter.clear();
                    }
                }
            });
        });
}

fn render_workbench_tab(
    ui: &mut Ui,
    p: &Palette,
    section: SettingsSection,
    width: f32,
    active: bool,
    matches_filter: bool,
    filtering: bool,
) -> bool {
    let desired = vec2(width, 32.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let painter = ui.painter();

    let fill = if active {
        p.surface
    } else if resp.hovered() {
        p.surface2
    } else if filtering && matches_filter {
        blend(p.bg, p.accent, 0.10)
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        Stroke::new(1.0_f32, p.line_soft())
    } else if filtering && matches_filter {
        Stroke::new(1.0_f32, p.accent.gamma_multiply(0.5))
    } else {
        Stroke::NONE
    };

    painter.rect_filled(rect, CornerRadius::same(7), fill);
    if stroke != Stroke::NONE {
        painter.rect_stroke(rect, CornerRadius::same(7), stroke, StrokeKind::Inside);
    }
    if active {
        let top_col = Color32::from_white_alpha(if p.dark { 22 } else { 170 });
        painter.line_segment(
            [pos2(rect.left() + 7.0, rect.top() + 0.75), pos2(rect.right() - 7.0, rect.top() + 0.75)],
            Stroke::new(1.0_f32, top_col),
        );
    }

    let text_col = if active {
        p.fg
    } else if !matches_filter {
        p.faint.gamma_multiply(0.65)
    } else if resp.hovered() {
        p.fg
    } else {
        p.muted
    };

    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        section.label(),
        FontId::proportional(13.0),
        text_col,
    );

    if filtering && matches_filter && !active {
        painter.circle_filled(pos2(rect.right() - 9.0, rect.center().y), 2.5, p.accent);
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(8),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn render_setup_strip(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    avail_w: f32,
) {
    let hotkey_val = if view.hotkey_display.is_empty() {
        "Right Ctrl"
    } else {
        view.hotkey_display
    };
    let speech_val = models::find_speech_entry(&view.model_status.active_speech_id)
        .map_or("Parakeet 0.6B", |e| {
            if e.id == PARAKEET_ID {
                "Parakeet 0.6B"
            } else {
                e.name
            }
        });
    let cleanup_val = if !view.settings.cleanup {
        "Off"
    } else if view.settings.local_model.trim().is_empty() {
        "Ollama default"
    } else {
        view.settings.local_model.as_str()
    };
    let theme_val = view.settings.theme.label();

    let chips: [(&str, &str, SettingsSection); 4] = [
        ("Hotkey", hotkey_val, SettingsSection::General),
        ("Speech", speech_val, SettingsSection::VoiceAi),
        ("Cleanup", cleanup_val, SettingsSection::VoiceAi),
        ("Theme", theme_val, SettingsSection::Appearance),
    ];

    let cols = if avail_w >= 560.0 { 4 } else { 2 };
    let gap = 8.0_f32;
    let chip_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(100.0);

    for (r_idx, row) in chips.chunks(cols).enumerate() {
        if r_idx > 0 {
            ui.add_space(gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &(k, v, target) in row {
                let is_cur_sec = state.section == target;
                let (rect, resp) = ui.allocate_exact_size(vec2(chip_w, 46.0), Sense::click());
                let painter = ui.painter();
                let fill = if resp.hovered() {
                    p.surface2
                } else {
                    p.card_fill()
                };
                let border = if resp.hovered() {
                    p.accent.gamma_multiply(0.7)
                } else if is_cur_sec {
                    p.line_soft()
                } else {
                    p.line_faint()
                };
                painter.rect_filled(rect, CornerRadius::same(8), fill);
                painter.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, border), StrokeKind::Inside);

                let text_w = (chip_w - 20.0).max(40.0);
                let k_gal = widgets::layout_clipped_legend(
                    painter,
                    k,
                    FontId::proportional(11.0),
                    p.muted,
                    text_w,
                );
                let v_gal = widgets::layout_clipped_legend(
                    painter,
                    v,
                    FontId::new(12.5, FontFamily::Name("semibold".into())),
                    p.fg,
                    text_w,
                );
                painter.galley(pos2(rect.left() + 10.0, rect.top() + 7.0), k_gal, p.muted);
                painter.galley(pos2(rect.left() + 10.0, rect.top() + 23.0), v_gal, p.fg);
                if resp.has_focus() {
                    painter.rect_stroke(
                        rect.expand(1.5),
                        CornerRadius::same(9),
                        Stroke::new(2.0_f32, p.accent),
                        StrokeKind::Outside,
                    );
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    state.filter.clear();
                    state.section = target;
                }
            }
        });
    }
}

fn render_section_content(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    query: &str,
    matching: &[SettingsSection],
    actions: &mut Vec<UiAction>,
) {
    if !query.is_empty() && matching.is_empty() {
        widgets::frame_titled(ui, p, "No matching settings", None, false, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Try a different search term or clear the filter.")
                        .size(13.0)
                        .color(p.muted),
                );
                ui.add_space(10.0);
                if widgets::secondary_btn(ui, p, "Clear filter", true).clicked() {
                    state.filter.clear();
                }
                ui.add_space(12.0);
            });
        });
        return;
    }

    match state.section {
        SettingsSection::General => render_general(ui, p, view, state, actions),
        SettingsSection::VoiceAi => render_voice_ai(ui, p, view, state, actions),
        SettingsSection::Snippets => render_snippets(ui, p, view, state, actions),
        SettingsSection::Appearance => render_appearance(ui, p, view, actions),
        SettingsSection::PromptLab => render_prompt_lab(ui, p, view, state, actions),
        SettingsSection::System => render_system(ui, p, view, state, actions),
        SettingsSection::Integrations => render_integrations_fallback(ui, p, view, actions),
    }
}

fn render_integrations_fallback(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    let scope = ui.scope(|ui| {
        widgets::frame_titled(ui, p, "Integrations (MCP, CLI & Deep Links)", None, false, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Connect AI agents via local MCP stdio, register draftr:// links, configure Vibe Coding roots, Call Auto-Detect, and screen-share exclusion.",
                    )
                    .size(13.0)
                    .color(p.muted),
                )
                .wrap(),
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::secondary_btn(ui, p, "Copy Claude MCP Config", true).clicked() {
                    actions.push(UiAction::CopyMcpConfig("claude-desktop".into()));
                }
                if widgets::secondary_btn(ui, p, "Test MCP Handshake", true).clicked() {
                    actions.push(UiAction::TestMcpHandshake);
                }
                let mut hide = view.settings.exclude_from_capture;
                if widgets::pill_toggle(ui, p, &mut hide).changed() {
                    actions.push(UiAction::SetExcludeFromCapture(hide));
                }
                ui.label(RichText::new("Hide from screen share").size(13.0).color(p.fg));
            });
        });
    });
    view.tour_registry.track("settings.integrations", &scope.response);
}

fn section_overline(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(11.5).strong().color(p.muted));
}

fn setting_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    let narrow = ui.available_width() < 430.0;
    if narrow {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(14.0).strong().color(p.fg));
            if let Some(sub) = subtitle {
                ui.label(RichText::new(sub).size(12.0).color(p.muted));
            }
            ui.add_space(4.0);
            control(ui);
        });
    } else {
        ui.horizontal(|ui| {
            let left_w = (ui.available_width() * 0.56).clamp(160.0, 420.0);
            ui.allocate_ui_with_layout(
                vec2(left_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.label(RichText::new(title).size(14.0).strong().color(p.fg));
                    if let Some(sub) = subtitle {
                        ui.label(RichText::new(sub).size(12.0).color(p.muted));
                    }
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        });
    }
}

fn setting_toggle_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: Option<&str>,
    value: &mut bool,
) -> bool {
    let mut changed = false;
    let avail = ui.available_width();

    if avail < 190.0 {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(14.0).strong().color(p.fg));
            if let Some(sub) = subtitle {
                ui.label(RichText::new(sub).size(12.0).color(p.muted));
            }
            ui.add_space(4.0);
            if widgets::pill_toggle(ui, p, value).changed() {
                changed = true;
            }
        });
    } else {
        let gap = 14.0_f32;
        let text_w = (avail - widgets::TOGGLE_WIDTH - gap).max(100.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(
                vec2(text_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(text_w);
                    ui.label(RichText::new(title).size(14.0).strong().color(p.fg));
                    if let Some(sub) = subtitle {
                        ui.label(RichText::new(sub).size(12.0).color(p.muted));
                    }
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if widgets::pill_toggle(ui, p, value).changed() {
                    changed = true;
                }
            });
        });
    }
    changed
}

// ---------------------------------------------------------------------------
// Section 1: General
// ---------------------------------------------------------------------------

fn render_general(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    if avail_w >= WORKBENCH_TWO_COL_MIN_W {
        let gap = 14.0_f32;
        let col_w = ((avail_w - gap) * 0.5).max(260.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_general_dictation_card(ui, p, view, actions);
                ui.add_space(12.0);
                render_general_screen_assistant_card(ui, p, view, state, actions);
            });
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_general_behavior_card(ui, p, view, actions);
            });
        });
    } else {
        render_general_dictation_card(ui, p, view, actions);
        ui.add_space(12.0);
        render_general_behavior_card(ui, p, view, actions);
        ui.add_space(12.0);
        render_general_screen_assistant_card(ui, p, view, state, actions);
    }
}

fn render_secondary_hotkey_combo(
    ui: &mut Ui,
    id_salt: &str,
    mut current: Option<Hotkey>,
    conflict_reason: impl Fn(Hotkey) -> Option<&'static str>,
) -> Option<Option<Hotkey>> {
    let selected_text = current.map_or("Off (not set)", Hotkey::label);
    let mut changed = false;
    ComboBox::from_id_salt(id_salt)
        .width(175.0)
        .selected_text(selected_text)
        .show_ui(ui, |ui| {
            if ui.selectable_value(&mut current, None, "Off (not set)").changed() {
                changed = true;
            }
            for hk in Hotkey::ALL {
                let reason = conflict_reason(hk);
                let text = match reason {
                    Some(r) => format!("{} ({r})", hk.label()),
                    None => hk.label().to_owned(),
                };
                ui.add_enabled_ui(reason.is_none(), |ui| {
                    if ui.selectable_value(&mut current, Some(hk), text).changed() {
                        changed = true;
                    }
                });
            }
        });
    changed.then_some(current)
}

fn render_general_dictation_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Dictation", None, false, |ui| {
        setting_row(
            ui,
            p,
            "Dictation hotkey",
            Some("Hold to talk or tap to lock hands-free dictation."),
            |ui| {
                let label = if view.hotkey_display.is_empty() {
                    "Right Ctrl"
                } else {
                    view.hotkey_display
                };
                if widgets::secondary_btn(ui, p, label, true)
                    .on_hover_text("Click to change dictation hotkey")
                    .clicked()
                {
                    actions.push(UiAction::OpenHotkeyPicker);
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Command Mode hotkey",
            Some("Highlight text in any app, press this key, and speak an edit."),
            |ui| {
                if let Some(next_hk) = render_secondary_hotkey_combo(
                    ui,
                    "settings_command_hotkey",
                    view.settings.command_hotkey,
                    |hk| {
                        if view.settings.assistant_hotkey == Some(hk) {
                            Some("assistant key")
                        } else if crate::settings_bridge::validate_command_hotkey_choice(
                            Some(hk),
                            view.settings,
                        )
                        .is_err()
                        {
                            Some("dictation key")
                        } else {
                            None
                        }
                    },
                ) {
                    actions.push(UiAction::SetCommandHotkey(next_hk));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Microphone",
            Some("Input device used for dictation and meeting notes."),
            |ui| {
                let mut selected = view.settings.microphone.clone();
                let current_label = if selected.is_empty() {
                    DEFAULT_MIC_LABEL.to_owned()
                } else {
                    selected.clone()
                };
                let mut changed = false;
                ComboBox::from_id_salt("settings_microphone")
                    .width(185.0)
                    .selected_text(current_label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(&mut selected, String::new(), DEFAULT_MIC_LABEL)
                            .changed()
                        {
                            changed = true;
                        }
                        for mic in view.mics {
                            if mic.is_empty() {
                                continue;
                            }
                            if ui.selectable_value(&mut selected, mic.clone(), mic).changed() {
                                changed = true;
                            }
                        }
                    });
                if changed {
                    actions.push(UiAction::SetMicrophone(selected));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "After dictation",
            Some("Where completed text is delivered."),
            |ui| {
                let mut dest = view.settings.destination;
                let opts = [
                    (Destination::LastApp, Destination::LastApp.label()),
                    (Destination::Workspace, Destination::Workspace.label()),
                ];
                let _sel_lbl = dest.label();
                if widgets::styled_combo(
                    ui,
                    "settings_destination",
                    &mut dest,
                    _sel_lbl,
                    185.0,
                    &opts,
                ) {
                    actions.push(UiAction::SetDestination(dest));
                }
            },
        );
    });
}

fn render_general_behavior_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Behavior", None, false, |ui| {
        let mut live_preview = view.settings.live_preview;
        let mut floating_card = view.settings.floating_card;
        let mut sounds = view.settings.sounds;
        let mut restore_clipboard = view.settings.restore_clipboard;
        let mut quiet_mode = view.settings.quiet_mode;
        let mut auto_pause_media = view.settings.auto_pause_media;
        let mut auto_resume_media = view.settings.auto_resume_media;

        if setting_toggle_row(
            ui,
            p,
            "Live preview",
            Some("Show partial words on the indicator while speaking."),
            &mut live_preview,
        ) {
            actions.push(UiAction::SetLivePreview(live_preview));
        }
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        if setting_toggle_row(
            ui,
            p,
            "Floating card",
            Some("Display the Lantern status card near the cursor."),
            &mut floating_card,
        ) {
            actions.push(UiAction::SetFloatingCard(floating_card));
        }
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        if setting_toggle_row(
            ui,
            p,
            "Sound cues",
            Some("Play subtle chimes when recording starts and stops."),
            &mut sounds,
        ) {
            actions.push(UiAction::SetSounds(sounds));
        }
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        if setting_toggle_row(
            ui,
            p,
            "Restore clipboard",
            Some("Put your previous clipboard contents back after pasting."),
            &mut restore_clipboard,
        ) {
            actions.push(UiAction::SetRestoreClipboard(restore_clipboard));
        }
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        if setting_toggle_row(
            ui,
            p,
            "Quiet / whisper mode",
            Some("Boosts soft speech and lowers the silence threshold."),
            &mut quiet_mode,
        ) {
            actions.push(UiAction::SetQuietMode(quiet_mode));
        }
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        if setting_toggle_row(
            ui,
            p,
            "Pause playing media while dictating",
            Some("Pauses active background audio or video during push-to-talk."),
            &mut auto_pause_media,
        ) {
            actions.push(UiAction::SetAutoPauseMedia(auto_pause_media));
        }
        ui.add_space(6.0);

        Frame::default()
            .inner_margin(Margin {
                left: 16,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.add_enabled_ui(auto_pause_media, |ui| {
                    if setting_toggle_row(
                        ui,
                        p,
                        "Auto-resume when recording stops",
                        Some("Resumes media paused by Draftr once recording ends."),
                        &mut auto_resume_media,
                    ) {
                        actions.push(UiAction::SetAutoResumeMedia(auto_resume_media));
                    }
                });
            });
    });
}

fn render_general_screen_assistant_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Screen Assistant", None, false, |ui| {
        setting_row(
            ui,
            p,
            "Screen Assistant hotkey",
            Some("Captures once on press (never watches in the background), answers out loud, and leaves your clipboard alone."),
            |ui| {
                if let Some(next_hk) = render_secondary_hotkey_combo(
                    ui,
                    "settings_assistant_hotkey",
                    view.settings.assistant_hotkey,
                    |hk| {
                        if view.settings.command_hotkey == Some(hk) {
                            Some("command key")
                        } else if crate::settings_bridge::validate_assistant_hotkey_choice(
                            Some(hk),
                            view.settings,
                        )
                        .is_err()
                        {
                            Some("dictation key")
                        } else {
                            None
                        }
                    },
                ) {
                    actions.push(UiAction::SetAssistantHotkey(next_hk));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Capture scope",
            Some("What to inspect when you press the Screen Assistant hotkey."),
            |ui| {
                let mut full = view.settings.assistant_capture_full_screen;
                let opts = [(false, "Active window"), (true, "Full monitor")];
                let lbl = if full { "Full monitor" } else { "Active window" };
                if widgets::styled_combo(ui, "settings_assistant_scope", &mut full, lbl, 175.0, &opts) {
                    actions.push(UiAction::SetAssistantCaptureFullScreen(full));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let is_live = view.settings.assistant_provider == PromptProvider::Gemini
            && view.settings.assistant_live_mode;
        let engine_opts: [((PromptProvider, bool), &str); 5] = [
            ((PromptProvider::Gemini, true), "Gemini Live (Instant voice)"),
            ((PromptProvider::Gemini, false), "Gemini (Streaming + TTS)"),
            ((PromptProvider::Anthropic, false), "Claude (Streaming + TTS)"),
            ((PromptProvider::OpenAi, false), "OpenAI (Streaming + TTS)"),
            ((PromptProvider::Local, false), "Local model (Ollama vision)"),
        ];
        let mut selected_engine = (view.settings.assistant_provider, is_live);
        let engine_lbl = engine_opts
            .iter()
            .find_map(|&(key, label)| (key == selected_engine).then_some(label))
            .unwrap_or("Local model (Ollama vision)");
        setting_row(
            ui,
            p,
            "Assistant engine",
            Some("Choose Gemini Live for instant spoken replies, or streaming text + TTS."),
            |ui| {
                if widgets::styled_combo(
                    ui,
                    "settings_assistant_engine",
                    &mut selected_engine,
                    engine_lbl,
                    195.0,
                    &engine_opts,
                ) {
                    actions.push(UiAction::SetAssistantEngine {
                        provider: selected_engine.0,
                        live_mode: selected_engine.1,
                    });
                }
            },
        );

        if view.settings.assistant_provider == PromptProvider::Local {
            ui.add_space(6.0);
            render_provider_local_model_row(
                ui,
                p,
                "settings_assistant_local_model",
                "Local vision model (e.g. gemma3:4b)",
                &view.settings.assistant_local_model,
                view.models,
                |m| actions.push(UiAction::SetAssistantLocalModel(m)),
            );
        } else {
            if let Some((warn, is_missing_key)) = crate::ui::provider_warning(
                view.settings.assistant_provider,
                view.settings.cloud_enabled,
                view.api_keys_present,
            ) {
                ui.add_space(4.0);
                widgets::badge(
                    ui,
                    p,
                    warn,
                    Some(if is_missing_key { p.rec } else { p.amber }),
                );
            } else if is_live {
                ui.add_space(4.0);
                widgets::badge(
                    ui,
                    p,
                    "Native voice · 15 s warm follow-up",
                    Some(p.green),
                );
            }

            if is_live {
                ui.add_space(6.0);
                setting_row(
                    ui,
                    p,
                    "Live voice",
                    Some("Built-in Gemini voice used for Screen Assistant replies."),
                    |ui| {
                        let mut selected_voice = crate::gemini_live::effective_live_voice(
                            &view.settings.assistant_live_voice,
                        );
                        let voice_lbl = crate::gemini_live::GEMINI_LIVE_VOICES
                            .iter()
                            .find_map(|&(id, label)| (id == selected_voice).then_some(label))
                            .unwrap_or("Aoede (Warm, natural)");
                        if widgets::styled_combo(
                            ui,
                            "settings_assistant_live_voice",
                            &mut selected_voice,
                            voice_lbl,
                            195.0,
                            &crate::gemini_live::GEMINI_LIVE_VOICES,
                        ) {
                            actions.push(UiAction::SetAssistantLiveVoice(
                                selected_voice.to_owned(),
                            ));
                        }
                    },
                );
                ui.add_space(6.0);
                setting_row(
                    ui,
                    p,
                    "Live model",
                    Some("Leave blank for Gemini's default native-audio model."),
                    |ui| {
                        let live_id = egui::Id::new("settings_assistant_live_model");
                        let focused = ui.ctx().memory(|m| m.has_focus(live_id));
                        if !focused
                            && state.assistant_live_model_error.is_none()
                            && state.assistant_live_model_input
                                != view.settings.assistant_live_model
                        {
                            state.assistant_live_model_input =
                                view.settings.assistant_live_model.clone();
                        }
                        let resp = ui.add(
                            TextEdit::singleline(&mut state.assistant_live_model_input)
                                .id(live_id)
                                .margin(Margin::symmetric(10, 7))
                                .hint_text(crate::gemini_live::DEFAULT_GEMINI_LIVE_MODEL)
                                .desired_width(190.0),
                        );
                        if resp.changed() {
                            actions.push(UiAction::SetAssistantLiveModel(
                                state.assistant_live_model_input.clone(),
                            ));
                        }
                    },
                );
                if let Some(err) = state.assistant_live_model_error.as_deref() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).size(12.0).color(p.rec));
                }
            }
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        if is_live {
            ui.label(
                RichText::new(
                    "Gemini Live replies with instant native audio and live transcript (press Esc to stop).",
                )
                .size(12.0)
                .color(p.muted),
            );
        } else {
            let mut speak = view.settings.assistant_speak_reply;
            if setting_toggle_row(
                ui,
                p,
                "Read answers aloud",
                Some("Speaks the reply out loud right after answering (press Esc to stop)."),
                &mut speak,
            ) {
                actions.push(UiAction::SetAssistantSpeakReply(speak));
            }

            if speak {
                ui.add_space(8.0);
                setting_row(
                    ui,
                    p,
                    "Spoken voice",
                    Some("Built-in Windows voice is free and offline; ElevenLabs uses your API key."),
                    |ui| {
                        let mut use_11 = view.settings.assistant_use_elevenlabs;
                        let opts = [
                            (false, "Windows voice (free)"),
                            (true, "ElevenLabs (API)"),
                        ];
                        let lbl = if use_11 {
                            "ElevenLabs (API)"
                        } else {
                            "Windows voice (free)"
                        };
                        if widgets::styled_combo(
                            ui,
                            "settings_assistant_tts",
                            &mut use_11,
                            lbl,
                            175.0,
                            &opts,
                        ) {
                            actions.push(UiAction::SetAssistantUseElevenLabs(use_11));
                        }
                    },
                );
                if view.settings.assistant_use_elevenlabs {
                    ui.add_space(4.0);
                    if !view.settings.cloud_enabled {
                        widgets::badge(
                            ui,
                            p,
                            "Paid cloud AI is off (falls back to Windows voice)",
                            Some(p.amber),
                        );
                    } else if !view.elevenlabs_key_present {
                        widgets::badge(
                            ui,
                            p,
                            "Set ELEVENLABS_API_KEY (falls back to Windows voice)",
                            Some(p.amber),
                        );
                    } else {
                        widgets::badge(ui, p, "ELEVENLABS_API_KEY ready", Some(p.green));
                    }
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Section 2: Voice & AI
// ---------------------------------------------------------------------------

fn render_voice_ai(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    if avail_w >= WORKBENCH_TWO_COL_MIN_W {
        let gap = 14.0_f32;
        let col_w = ((avail_w - gap) * 0.5).max(260.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_voice_speech_card(ui, p, view, actions);
            });
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_voice_formatting_card(ui, p, view, actions);
                ui.add_space(12.0);
                render_voice_tone_card(ui, p, view, state, actions);
            });
        });
    } else {
        render_voice_speech_card(ui, p, view, actions);
        ui.add_space(12.0);
        render_voice_formatting_card(ui, p, view, actions);
        ui.add_space(12.0);
        render_voice_tone_card(ui, p, view, state, actions);
    }
}

fn render_voice_speech_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Speech recognition", None, false, |ui| {
        setting_row(
            ui,
            p,
            "Speech engine",
            Some("Choose how Draftr runs speech-to-text locally."),
            |ui| {
                let mut choice = view.settings.speech_engine;
                let opts = [
                    (SpeechChoice::Auto, SpeechChoice::Auto.label()),
                    (SpeechChoice::Transcribe, SpeechChoice::Transcribe.label()),
                    (SpeechChoice::WhisperCli, SpeechChoice::WhisperCli.label()),
                ];
                let _sel_lbl = choice.label();
                if widgets::styled_combo(
                    ui,
                    "settings_speech_engine",
                    &mut choice,
                    _sel_lbl,
                    175.0,
                    &opts,
                ) {
                    actions.push(UiAction::SetSpeechEngine(choice));
                }
            },
        );

        ui.add_space(10.0);
        widgets::hline_soft(ui, p);
        ui.add_space(10.0);

        section_overline(ui, p, "Speech models");
        ui.add_space(6.0);

        let ms = view.model_status;
        if ms.install_active && ms.install_kind != "cleanup" {
            Frame::default()
                .fill(blend(p.surface, p.accent, 0.08))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let target_name = models::find_speech_entry(&ms.install_target_id)
                        .map_or(ms.install_target_id.as_str(), |e| e.name);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Installing {target_name}"))
                                .size(13.0)
                                .strong()
                                .color(p.fg),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::danger_btn(ui, p, "Cancel", true).clicked() {
                                actions.push(UiAction::CancelModelInstall);
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.add(
                        ProgressBar::new(ms.install_progress.clamp(0.0, 1.0))
                            .show_percentage()
                            .animate(true),
                    );
                    if !ms.install_stage.is_empty() {
                        ui.add_space(3.0);
                        ui.label(RichText::new(&ms.install_stage).size(11.5).color(p.muted));
                    }
                });
            ui.add_space(8.0);
        }

        if let Some(err) = ms
            .install_error
            .as_deref()
            .filter(|s| !s.is_empty() && ms.install_kind != "cleanup")
        {
            ui.label(RichText::new(err).size(12.5).color(p.rec));
            ui.add_space(6.0);
        }

        for (idx, entry) in SPEECH_CATALOG.iter().enumerate() {
            if idx > 0 {
                ui.add_space(6.0);
                widgets::hline_soft(ui, p);
                ui.add_space(6.0);
            }
            let installed = if entry.id == PARAKEET_ID {
                ms.parakeet_installed
            } else {
                ms.installed_whisper_ids.contains(entry.id)
            };
            let active = ms.active_speech_id == entry.id;
            let installing_this = ms.install_active && ms.install_target_id == entry.id;

            ui.horizontal(|ui| {
                let info_w = (ui.available_width() - 125.0).max(150.0);
                ui.allocate_ui_with_layout(
                    vec2(info_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(entry.name).size(13.5).strong().color(p.fg));
                            widgets::badge(ui, p, entry.tag, None);
                        });
                        ui.label(
                            RichText::new(format!("{} MB, {}", entry.size_mb, entry.ram_note))
                                .size(11.5)
                                .color(p.faint),
                        );
                        ui.label(RichText::new(entry.note).size(12.0).color(p.muted));
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if active {
                        widgets::badge(ui, p, "Active", Some(p.green));
                    } else if installing_this {
                        widgets::badge(ui, p, "Installing…", Some(p.amber));
                    } else if installed {
                        if widgets::secondary_btn(ui, p, "Use", !ms.install_active).clicked() {
                            actions.push(UiAction::SelectSpeechModel(entry.id.to_owned()));
                        }
                        widgets::badge(ui, p, "Installed", Some(p.accent));
                    } else if widgets::secondary_btn(ui, p, "Install", !ms.install_active).clicked()
                    {
                        actions.push(UiAction::InstallSpeechModel(entry.id.to_owned()));
                    }
                });
            });
        }
    });
}

fn render_voice_formatting_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    let (ollama_lbl, ollama_tint) = if view.ollama_available {
        ("Ollama ready", Some(p.green))
    } else {
        ("Ollama offline", Some(p.amber))
    };
    widgets::frame_titled_badge(ui, p, "AI formatting", ollama_lbl, ollama_tint, false, |ui| {
        let mut cleanup = view.settings.cleanup;
        if setting_toggle_row(
            ui,
            p,
            "AI formatting",
            Some("Clean up punctuation, fillers, and phrasing locally with Ollama."),
            &mut cleanup,
        ) {
            actions.push(UiAction::SetCleanup(cleanup));
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Formatting style",
            Some("How much Draftr tightens phrasing when cleaning up speech."),
            |ui| {
                let mut style = view.settings.style;
                let opts = [
                    (Style::Tighten, Style::Tighten.label()),
                    (Style::Clean, Style::Clean.label()),
                ];
                let _sel_lbl = style.label();
                if widgets::styled_combo(
                    ui,
                    "settings_formatting_style",
                    &mut style,
                    _sel_lbl,
                    165.0,
                    &opts,
                ) {
                    actions.push(UiAction::SetStyle(style));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Local Ollama model",
            Some("Model used for dictation cleanup and command mode."),
            |ui| {
                if widgets::secondary_btn(ui, p, "Refresh", true).clicked() {
                    actions.push(UiAction::RefreshModels);
                }
                let mut model = view.settings.local_model.clone();
                let selected_label = if model.is_empty() {
                    "Select model…".to_owned()
                } else {
                    model.clone()
                };
                let mut changed = false;
                ComboBox::from_id_salt("settings_local_model")
                    .width(155.0)
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        if view.models.is_empty() {
                            ui.label(
                                RichText::new("No local Ollama models detected")
                                    .size(12.0)
                                    .color(p.muted),
                            );
                        } else {
                            for m in view.models {
                                if ui.selectable_value(&mut model, m.clone(), m).changed() {
                                    changed = true;
                                }
                            }
                        }
                    });
                if changed {
                    actions.push(UiAction::SetLocalModel(model));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let ms = view.model_status;
        section_overline(ui, p, "Recommended Ollama models");
        ui.add_space(6.0);
        if ms.install_active && ms.install_kind == "cleanup" {
            Frame::default()
                .fill(blend(p.surface, p.accent, 0.08))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let target_name = models::find_cleanup_entry(&ms.install_target_id)
                        .map_or(ms.install_target_id.as_str(), |e| e.name);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Downloading {target_name}"))
                                .size(13.0)
                                .strong()
                                .color(p.fg),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::danger_btn(ui, p, "Cancel", true).clicked() {
                                actions.push(UiAction::CancelModelInstall);
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.add(
                        ProgressBar::new(ms.install_progress.clamp(0.0, 1.0))
                            .show_percentage()
                            .animate(true),
                    );
                    if !ms.install_stage.is_empty() {
                        ui.add_space(3.0);
                        ui.label(RichText::new(&ms.install_stage).size(11.5).color(p.muted));
                    }
                });
            ui.add_space(8.0);
        }
        if let Some(err) = ms
            .install_error
            .as_deref()
            .filter(|s| !s.is_empty() && ms.install_kind == "cleanup")
        {
            ui.label(RichText::new(err).size(12.5).color(p.rec));
            ui.add_space(6.0);
        }
        for (idx, entry) in CLEANUP_CATALOG.iter().enumerate() {
            if idx > 0 {
                ui.add_space(6.0);
                widgets::hline_soft(ui, p);
                ui.add_space(6.0);
            }
            let installed_name = find_installed_ollama_model(view.models, entry.id);
            let active = installed_name.is_some()
                && find_installed_ollama_model(
                    std::slice::from_ref(&view.settings.local_model),
                    entry.id,
                )
                .is_some();
            let downloading_this =
                ms.install_active && ms.install_kind == "cleanup" && ms.install_target_id == entry.id;

            ui.horizontal(|ui| {
                let info_w = (ui.available_width() - 145.0).max(140.0);
                ui.allocate_ui_with_layout(
                    vec2(info_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(entry.name).size(13.0).strong().color(p.fg));
                            widgets::badge(ui, p, entry.tier, None);
                        });
                        ui.label(
                            RichText::new(format!("{} · {}", entry.size_gb, entry.note))
                                .size(11.5)
                                .color(p.muted),
                        );
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if downloading_this {
                        widgets::badge(ui, p, "Downloading…", Some(p.amber));
                    } else if active {
                        widgets::badge(ui, p, "Active", Some(p.green));
                    } else if let Some(exact_name) = installed_name {
                        if widgets::secondary_btn(ui, p, "Use", !ms.install_active).clicked() {
                            actions.push(UiAction::SetLocalModel(exact_name.to_owned()));
                        }
                        widgets::badge(ui, p, "Installed", Some(p.accent));
                    } else {
                        let can_download = view.ollama_available && !ms.install_active;
                        let mut btn = widgets::secondary_btn(ui, p, "Download", can_download);
                        if !view.ollama_available {
                            btn = btn.on_hover_text("Start Ollama to download models");
                        }
                        if btn.clicked() {
                            actions.push(UiAction::InstallCleanupModel(entry.id.to_owned()));
                        }
                    }
                });
            });
        }

        ui.add_space(10.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Model benchmarker",
            Some("Measure cleanup accuracy and latency across installed Ollama models."),
            |ui| {
                if ms.benchmark_active {
                    if widgets::danger_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::CancelBenchmark);
                    }
                } else {
                    let can_run = view.ollama_available && !view.models.is_empty();
                    if widgets::secondary_btn(ui, p, "Run benchmark", can_run).clicked() {
                        actions.push(UiAction::StartBenchmark);
                    }
                }
            },
        );

        if ms.benchmark_active {
            ui.add_space(6.0);
            ui.add(
                ProgressBar::new(ms.benchmark_progress.clamp(0.0, 1.0))
                    .show_percentage()
                    .animate(true),
            );
            if !ms.benchmark_stage.is_empty() {
                ui.add_space(3.0);
                ui.label(RichText::new(&ms.benchmark_stage).size(11.5).color(p.muted));
            }
        }

        if let Some(err) = ms.benchmark_error.as_deref().filter(|s| !s.is_empty()) {
            ui.add_space(4.0);
            ui.label(RichText::new(err).size(12.5).color(p.rec));
        }

        if !ms.saved_benchmarks.results.is_empty() {
            ui.add_space(8.0);
            Frame::default()
                .fill(p.bg)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Grid::new("settings_benchmark_table")
                        .num_columns(3)
                        .spacing(vec2(16.0, 6.0))
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label(RichText::new("Model").size(12.0).strong().color(p.muted));
                            ui.label(
                                RichText::new("Pass score").size(12.0).strong().color(p.muted),
                            );
                            ui.label(
                                RichText::new("Median latency")
                                    .size(12.0)
                                    .strong()
                                    .color(p.muted),
                            );
                            ui.end_row();

                            for rec in ms.saved_benchmarks.results.values() {
                                ui.label(RichText::new(&rec.model).size(12.5).color(p.fg));
                                let ratio = if rec.cases > 0 {
                                    rec.passed as f32 / rec.cases as f32
                                } else {
                                    0.0
                                };
                                let score_col = if ratio >= 0.85 {
                                    p.green
                                } else if ratio >= 0.6 {
                                    p.amber
                                } else {
                                    p.rec
                                };
                                ui.label(
                                    RichText::new(format!("{}/{}", rec.passed, rec.cases))
                                        .size(12.5)
                                        .strong()
                                        .color(score_col),
                                );
                                ui.label(
                                    RichText::new(format!("{:.2}s", rec.median_seconds))
                                        .size(12.5)
                                        .color(p.muted),
                                );
                                ui.end_row();
                            }
                        });
                });
        }
    });
}

fn render_voice_tone_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "App-Aware Tone & Style", None, false, |ui| {
        let mut auto_tone = view.settings.auto_app_tone;
        if setting_toggle_row(
            ui,
            p,
            "Auto-detect tone by app",
            Some("Casual for chat, polished for email or docs, technical for code"),
            &mut auto_tone,
        ) {
            actions.push(UiAction::SetAutoAppTone(auto_tone));
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        section_overline(ui, p, "Custom app rules");
        ui.add_space(6.0);

        let mut submit_rule = false;
        ui.horizontal_wrapped(|ui| {
            let input_w = (ui.available_width() - 210.0).clamp(120.0, 220.0);
            let resp = ui.add(
                TextEdit::singleline(&mut state.tone_app_input)
                    .hint_text("App name (e.g. Slack, VS Code)")
                    .desired_width(input_w),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit_rule = true;
            }

            let tone_opts: Vec<(TonePreset, &str)> =
                TonePreset::ALL.iter().map(|&t| (t, t.label())).collect();
            let _sel_lbl = state.tone_preset_input.label();
            widgets::styled_combo(
                ui,
                "settings_tone_preset_add",
                &mut state.tone_preset_input,
                _sel_lbl,
                110.0,
                &tone_opts,
            );

            if widgets::primary_btn(ui, p, "Add rule", true).clicked() {
                submit_rule = true;
            }
        });

        if submit_rule {
            actions.push(UiAction::AddAppToneRule {
                app: state.tone_app_input.clone(),
                tone: state.tone_preset_input,
            });
        }

        if let Some(err) = state.tone_error.as_deref().filter(|s| !s.is_empty()) {
            ui.add_space(4.0);
            ui.label(RichText::new(err).size(12.5).color(p.rec));
        }

        ui.add_space(8.0);
        if view.settings.app_tone_rules.is_empty() {
            ui.label(
                RichText::new("No custom rules yet. Built-in app matching applies when enabled.")
                    .size(12.5)
                    .color(p.muted),
            );
        } else {
            for (idx, rule) in view.settings.app_tone_rules.iter().enumerate() {
                if idx > 0 {
                    widgets::hline_soft(ui, p);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&rule.app).size(13.5).strong().color(p.fg));
                    widgets::badge(ui, p, rule.tone.label(), Some(p.accent));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_btn(ui, p, "Remove", true).clicked() {
                            actions.push(UiAction::DeleteAppToneRule(idx));
                        }
                    });
                });
                ui.add_space(4.0);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Section 3: Snippets
// ---------------------------------------------------------------------------

fn render_snippets(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    if state.editing_snippet_idx.is_some_and(|i| i >= view.settings.snippets.len()) {
        state.editing_snippet_idx = None;
    }

    let avail_w = ui.available_width();
    if avail_w >= WORKBENCH_TWO_COL_MIN_W {
        let gap = 14.0_f32;
        let col_w = ((avail_w - gap) * 0.5).max(260.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_snippets_form_card(ui, p, state, actions);
            });
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_snippets_list_card(ui, p, view, state, actions);
            });
        });
    } else {
        render_snippets_form_card(ui, p, state, actions);
        ui.add_space(12.0);
        render_snippets_list_card(ui, p, view, state, actions);
    }
}

fn render_snippets_form_card(
    ui: &mut Ui,
    p: &Palette,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let card_title = if state.editing_snippet_idx.is_some() {
        "Edit voice snippet"
    } else {
        "Add voice snippet"
    };
    widgets::frame_titled(ui, p, card_title, None, false, |ui| {
        let trigger_id = Id::new(SNIPPET_TRIGGER_ID);
        let expansion_id = Id::new(SNIPPET_EXPANSION_ID);
        let ctrl_enter = ui.memory(|m| m.has_focus(trigger_id) || m.has_focus(expansion_id))
            && ui.input_mut(|i| {
                i.consume_key(Modifiers::COMMAND, Key::Enter)
                    || i.consume_key(Modifiers::CTRL, Key::Enter)
            });

        ui.add(
            egui::Label::new(
                RichText::new("Spoken triggers expand with whole-word safety so short phrases never fire inside longer words.")
                    .size(12.0)
                    .color(p.muted),
            )
            .wrap(),
        );
        ui.add_space(8.0);

        ui.label(RichText::new("Spoken trigger").size(12.5).color(p.muted));
        ui.add_space(3.0);
        ui.add(
            TextEdit::singleline(&mut state.snippet_trigger)
                .id(trigger_id)
                .margin(Margin::symmetric(10, 7))
                .hint_text("e.g. my email")
                .desired_width(ui.available_width()),
        );

        ui.add_space(8.0);
        ui.label(RichText::new("Expansion text").size(12.5).color(p.muted));
        ui.add_space(3.0);
        ui.add(
            TextEdit::multiline(&mut state.snippet_expansion)
                .id(expansion_id)
                .desired_rows(3)
                .margin(Margin::symmetric(10, 7))
                .hint_text("e.g. alex@example.com")
                .desired_width(ui.available_width()),
        );

        if let Some(err) = state.snippet_error.as_deref().filter(|s| !s.is_empty()) {
            ui.add_space(6.0);
            ui.label(RichText::new(err).size(12.5).color(p.rec));
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let submit_lbl = if state.editing_snippet_idx.is_some() {
                "Save snippet"
            } else {
                "Add snippet"
            };
            if widgets::primary_btn(ui, p, submit_lbl, true).clicked() || ctrl_enter {
                if let Some(idx) = state.editing_snippet_idx {
                    actions.push(UiAction::UpdateSnippet {
                        index: idx,
                        trigger: state.snippet_trigger.clone(),
                        expansion: state.snippet_expansion.clone(),
                    });
                } else {
                    actions.push(UiAction::AddSnippet {
                        trigger: state.snippet_trigger.clone(),
                        expansion: state.snippet_expansion.clone(),
                    });
                }
            }
            if state.editing_snippet_idx.is_some() && widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                state.editing_snippet_idx = None;
                state.snippet_trigger.clear();
                state.snippet_expansion.clear();
                state.snippet_error = None;
            }
        });
    });
}

fn render_snippets_list_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let n = view.settings.snippets.len();
    let suffix = if n == 1 { "snippet" } else { "snippets" };
    let count_badge = format!("{n} {suffix}");

    if view.settings.snippets.is_empty() {
        widgets::frame_titled(ui, p, "Saved snippets", Some(&count_badge), false, |ui| {
            ui.label(
                RichText::new(
                    "No snippets saved yet. Add a trigger phrase for email addresses, links, or standard sign-offs.",
                )
                .size(13.0)
                .color(p.muted),
            );
        });
    } else {
        widgets::frame_titled(ui, p, "Saved snippets", Some(&count_badge), false, |ui| {
            for (idx, snippet) in view.settings.snippets.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(6.0);
                    widgets::hline_soft(ui, p);
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    let preview_w = (ui.available_width() - 125.0).max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(preview_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.label(
                                RichText::new(&snippet.trigger).size(13.5).strong().color(p.fg),
                            );
                            let preview = truncate_preview(&snippet.expansion, 140);
                            ui.label(RichText::new(preview).size(12.5).color(p.muted));
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if widgets::ghost_btn(ui, p, "Delete", true).clicked() {
                            actions.push(UiAction::DeleteSnippet(idx));
                        }
                        if widgets::ghost_btn(ui, p, "Edit", true).clicked() {
                            state.editing_snippet_idx = Some(idx);
                            state.snippet_trigger = snippet.trigger.clone();
                            state.snippet_expansion = snippet.expansion.clone();
                            state.snippet_error = None;
                            ui.ctx().memory_mut(|m| m.request_focus(Id::new(SNIPPET_TRIGGER_ID)));
                        }
                    });
                });
            }
        });
    }
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    let single_line: String = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ↵ ");
    let count = single_line.chars().count();
    if count <= max_chars {
        single_line
    } else {
        let mut out: String = single_line.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

// ---------------------------------------------------------------------------
// Section 4: Appearance
// ---------------------------------------------------------------------------

fn render_appearance(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    // Color scheme card
    let themes = ThemeId::ALL;
    let total = themes.len();
    let cur_idx = themes
        .iter()
        .position(|&t| t == view.settings.theme)
        .unwrap_or(0);
    let theme_badge = format!("{} · {}/{}", view.settings.theme.label(), cur_idx + 1, total);
    widgets::frame_titled(ui, p, "Color scheme", Some(&theme_badge), false, |ui| {
        // Right-aligned quick prev/next cycler first so description wraps safely on narrow widths
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let next_btn = egui::Button::new(RichText::new("›").size(15.0).color(p.fg))
                    .fill(p.surface2)
                    .stroke(Stroke::new(1.0_f32, p.line_soft()))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(vec2(30.0, 30.0));
                if ui
                    .add(next_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Next color scheme")
                    .clicked()
                {
                    actions.push(UiAction::SetTheme(themes[(cur_idx + 1) % total]));
                }

                let prev_btn = egui::Button::new(RichText::new("‹").size(15.0).color(p.fg))
                    .fill(p.surface2)
                    .stroke(Stroke::new(1.0_f32, p.line_soft()))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(vec2(30.0, 30.0));
                if ui
                    .add(prev_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Previous color scheme")
                    .clicked()
                {
                    actions.push(UiAction::SetTheme(themes[(cur_idx + total - 1) % total]));
                }

                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new("Pick any WCAG AA palette. Previews update instantly across Draftr.")
                                .size(12.5)
                                .color(p.muted),
                        )
                        .wrap(),
                    );
                });
            });
        });

        ui.add_space(10.0);

        // Compact 6x2 grid (3x4 on narrow < 560px)
        let avail = ui.available_width();
        let cols: usize = if avail >= 560.0 { 6 } else { 3 };
        let gap = 8.0;
        let tile_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
            .floor()
            .max(76.0);

        for row in themes.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &theme in row {
                    let selected = theme == view.settings.theme;
                    if widgets::theme_tile_3band(ui, p, theme, selected, tile_w).clicked() {
                        actions.push(UiAction::SetTheme(theme));
                    }
                }
            });
            ui.add_space(gap);
        }
    });

    ui.add_space(12.0);

    // Layout card
    widgets::frame_titled(
        ui,
        p,
        "Layout",
        Some(view.settings.layout.label()),
        false,
        |ui| {
        ui.add_space(4.0);
        let avail = ui.available_width();
        if avail >= 480.0 {
            let gap = 10.0;
            let tile_w = ((avail - gap * 2.0) / 3.0).floor().max(130.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for layout in LayoutId::ALL {
                    let selected = layout == view.settings.layout;
                    if widgets::layout_tile(ui, p, layout, selected, tile_w).clicked() {
                        actions.push(UiAction::SetLayout(layout));
                    }
                }
            });
        } else {
            for layout in LayoutId::ALL {
                let selected = layout == view.settings.layout;
                if widgets::layout_tile(ui, p, layout, selected, avail).clicked() {
                    actions.push(UiAction::SetLayout(layout));
                }
                ui.add_space(8.0);
            }
        }
    });

    ui.add_space(12.0);

    // Text size / Zoom compact row
    widgets::frame_titled(ui, p, "Display", None, false, |ui| {
        setting_row(
            ui,
            p,
            "Text size / Zoom",
            Some("Scale interface text and controls across Draftr."),
            |ui| {
                let can_reset = (view.settings.zoom - 1.0).abs() > 0.005;
                if widgets::secondary_btn(ui, p, "Reset (100%)", can_reset).clicked() {
                    actions.push(UiAction::SetZoom(1.0));
                }
                ui.add_space(6.0);
                let mut zoom = view.settings.zoom.clamp(0.85, 1.35);
                let slider = Slider::new(&mut zoom, 0.85..=1.35)
                    .step_by(0.05)
                    .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as i32));
                if ui.add(slider).changed() {
                    actions.push(UiAction::SetZoom(zoom));
                }
            },
        );
    });
}

// ---------------------------------------------------------------------------
// Section 5: Prompt Lab
// ---------------------------------------------------------------------------

fn render_prompt_lab(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    if avail_w >= WORKBENCH_TWO_COL_MIN_W {
        let gap = 14.0_f32;
        let col_w = ((avail_w - gap) * 0.5).max(260.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_prompt_lab_targets_card(ui, p, view, actions);
            });
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_prompt_lab_cloud_card(ui, p, view, state, actions);
            });
        });
    } else {
        render_prompt_lab_targets_card(ui, p, view, actions);
        ui.add_space(12.0);
        render_prompt_lab_cloud_card(ui, p, view, state, actions);
    }
}

fn render_prompt_lab_targets_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Target & AI providers", None, false, |ui| {
        setting_row(
            ui,
            p,
            "Default prompt target",
            Some("Tailor engineered prompts for coding agents or general AI."),
            |ui| {
                let mut target = view.settings.prompt_target;
                let opts = [
                    (PromptTarget::Auto, PromptTarget::Auto.label()),
                    (PromptTarget::ClaudeCode, PromptTarget::ClaudeCode.label()),
                    (PromptTarget::General, PromptTarget::General.label()),
                ];
                let _sel_lbl = target.label();
                if widgets::styled_combo(
                    ui,
                    "settings_prompt_target",
                    &mut target,
                    _sel_lbl,
                    185.0,
                    &opts,
                ) {
                    actions.push(UiAction::SetPromptTarget(target));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let provider_opts: Vec<(PromptProvider, &str)> = PromptProvider::ALL
            .iter()
            .map(|&prov| (prov, prov.label()))
            .collect();

        setting_row(
            ui,
            p,
            "Writing AI",
            Some("Provider that drafts and rewrites prompts in Prompt Lab."),
            |ui| {
                let mut prov = view.settings.prompt_engine;
                let _sel_lbl = prov.label();
                if widgets::styled_combo(
                    ui,
                    "settings_prompt_engine",
                    &mut prov,
                    _sel_lbl,
                    175.0,
                    &provider_opts,
                ) {
                    actions.push(UiAction::SetPromptEngine(prov));
                }
            },
        );

        if view.settings.prompt_engine == PromptProvider::Local {
            ui.add_space(6.0);
            render_provider_local_model_row(
                ui,
                p,
                "settings_engine_local_model",
                "Local model for writing",
                &view.settings.engine_local_model,
                view.models,
                |m| actions.push(UiAction::SetEngineLocalModel(m)),
            );
        } else if let Some((warn, is_missing_key)) = crate::ui::provider_warning(
            view.settings.prompt_engine,
            view.settings.cloud_enabled,
            view.api_keys_present,
        ) {
            ui.add_space(4.0);
            widgets::badge(
                ui,
                p,
                warn,
                Some(if is_missing_key { p.rec } else { p.amber }),
            );
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Checking AI",
            Some("Provider that scores drafts and highlights gaps."),
            |ui| {
                let mut prov = view.settings.prompt_judge;
                let _sel_lbl = prov.label();
                if widgets::styled_combo(
                    ui,
                    "settings_prompt_judge",
                    &mut prov,
                    _sel_lbl,
                    175.0,
                    &provider_opts,
                ) {
                    actions.push(UiAction::SetPromptJudge(prov));
                }
            },
        );

        if view.settings.prompt_judge == PromptProvider::Local {
            ui.add_space(6.0);
            render_provider_local_model_row(
                ui,
                p,
                "settings_judge_local_model",
                "Local model for checking",
                &view.settings.judge_local_model,
                view.models,
                |m| actions.push(UiAction::SetJudgeLocalModel(m)),
            );
        } else if let Some((warn, is_missing_key)) = crate::ui::provider_warning(
            view.settings.prompt_judge,
            view.settings.cloud_enabled,
            view.api_keys_present,
        ) {
            ui.add_space(4.0);
            widgets::badge(
                ui,
                p,
                warn,
                Some(if is_missing_key { p.rec } else { p.amber }),
            );
        }
    });
}

fn render_prompt_lab_cloud_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Paid cloud APIs", None, false, |ui| {
        let mut cloud = view.settings.cloud_enabled;
        if setting_toggle_row(
            ui,
            p,
            "Allow paid cloud APIs",
            Some("Enable Anthropic, OpenAI, or Gemini when selected above."),
            &mut cloud,
        ) {
            actions.push(UiAction::SetCloudEnabled(cloud));
        }
        if !cloud
            && (view.settings.prompt_engine != PromptProvider::Local
                || view.settings.prompt_judge != PromptProvider::Local)
        {
            ui.add_space(4.0);
            widgets::badge(ui, p, "Required for selected cloud AI", Some(p.amber));
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Claude model",
            Some("Model identifier used when Claude is selected."),
            |ui| {
                let claude_id = egui::Id::new("settings_claude_model");
                let was_focused_id = claude_id.with("was_focused");
                let claude_focused = ui.ctx().memory(|m| m.has_focus(claude_id));
                let claude_had_focus = ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(was_focused_id))
                    .unwrap_or(false);
                // Skip syncing on the focus-lost frame itself so a still-debouncing edit
                // cannot briefly reset to the pre-debounce settings value before FlushClaudeModel runs.
                if !claude_focused
                    && !claude_had_focus
                    && state.claude_model_error.is_none()
                    && state.claude_model_input != view.settings.claude_model
                {
                    state.claude_model_input = view.settings.claude_model.clone();
                }
                let resp = ui.add(
                    TextEdit::singleline(&mut state.claude_model_input)
                        .id(claude_id)
                        .margin(Margin::symmetric(10, 7))
                        .hint_text("claude-haiku-5-5")
                        .desired_width(185.0),
                );
                if resp.changed() {
                    actions.push(UiAction::SetClaudeModel(state.claude_model_input.clone()));
                }
                if resp.lost_focus() {
                    actions.push(UiAction::FlushClaudeModel);
                }
                let still_focused = resp.has_focus();
                ui.ctx()
                    .data_mut(|d| d.insert_temp(was_focused_id, still_focused));
            },
        );
        if let Some(err) = state.claude_model_error.as_deref() {
            ui.add_space(4.0);
            ui.label(RichText::new(err).size(12.0).color(p.rec));
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        section_overline(ui, p, "Environment API keys");
        ui.add_space(6.0);
        let (has_anthropic, has_openai, has_gemini) = view.api_keys_present;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            render_env_key_badge(ui, p, "ANTHROPIC_API_KEY", has_anthropic);
            render_env_key_badge(ui, p, "OPENAI_API_KEY", has_openai);
            render_env_key_badge(ui, p, "GEMINI_API_KEY", has_gemini);
        });
    });
}

fn render_provider_local_model_row(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    label: &str,
    current: &str,
    models: &[String],
    mut on_change: impl FnMut(String),
) {
    setting_row(ui, p, label, None, |ui| {
        let mut selected = current.to_owned();
        let display = if selected.is_empty() {
            "Use default Ollama model".to_owned()
        } else {
            selected.clone()
        };
        let mut changed = false;
        ComboBox::from_id_salt(id)
            .width(190.0)
            .selected_text(display)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_value(&mut selected, String::new(), "Use default Ollama model")
                    .changed()
                {
                    changed = true;
                }
                for m in models {
                    if ui.selectable_value(&mut selected, m.clone(), m).changed() {
                        changed = true;
                    }
                }
            });
        if changed {
            on_change(selected);
        }
    });
}

fn render_env_key_badge(ui: &mut Ui, p: &Palette, name: &str, present: bool) {
    let text = if present {
        format!("{name}: Set")
    } else {
        format!("{name}: Not set")
    };
    let tint = if present { Some(p.green) } else { None };
    widgets::badge(ui, p, &text, tint);
}

// ---------------------------------------------------------------------------
// Section 6: System
// ---------------------------------------------------------------------------

fn render_system(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    if avail_w >= WORKBENCH_TWO_COL_MIN_W {
        let gap = 14.0_f32;
        let col_w = ((avail_w - gap) * 0.5).max(260.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_system_updates_card(ui, p, view, actions);
                ui.add_space(12.0);
                render_system_maintenance_card(ui, p, state, actions);
            });
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_system_shortcuts_card(ui, p, view);
                ui.add_space(12.0);
                render_system_diagnostics_card(ui, p, state, actions);
            });
        });
    } else {
        render_system_updates_card(ui, p, view, actions);
        ui.add_space(12.0);
        render_system_shortcuts_card(ui, p, view);
        ui.add_space(12.0);
        render_system_maintenance_card(ui, p, state, actions);
        ui.add_space(12.0);
        render_system_diagnostics_card(ui, p, state, actions);
    }
}

fn render_system_updates_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    let ver_badge = format!("v{}", crate::updater::CURRENT_VERSION);
    widgets::frame_titled(ui, p, "App updates", Some(&ver_badge), false, |ui| {
        use crate::updater::{UpdatePhase, CURRENT_VERSION};

        let (status_title, status_sub, is_err) = match &view.update_status.phase {
            UpdatePhase::Idle => (
                "Signed updates via GitHub Releases".to_owned(),
                "Checks verify an Ed25519 signature and SHA-256 hash before replacing Draftr."
                    .to_owned(),
                false,
            ),
            UpdatePhase::Checking => (
                "Checking for updates…".to_owned(),
                "Contacting GitHub Releases for Draftr.".to_owned(),
                false,
            ),
            UpdatePhase::UpToDate => (
                "You're up to date".to_owned(),
                format!("Draftr v{CURRENT_VERSION} is the latest verified release."),
                false,
            ),
            UpdatePhase::Available(u) => {
                let mb = u.size as f64 / (1024.0 * 1024.0);
                let sub = if u.notes.is_empty() {
                    format!("Signed Draftr update ({mb:.1} MB) ready to download and install.")
                } else {
                    format!("{mb:.1} MB: {}", u.notes)
                };
                (format!("Draftr v{} is available", u.version), sub, false)
            }
            UpdatePhase::Downloading {
                update,
                downloaded,
                total,
            } => {
                let pct = if *total > 0 {
                    ((*downloaded as f64 / *total as f64) * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };
                (
                    format!("Downloading Draftr v{}… ({pct:.0}%)", update.version),
                    "Verifying signature and SHA-256 before restarting.".to_owned(),
                    false,
                )
            }
            UpdatePhase::ReadyToApply { update, .. } => (
                format!("Ready to install Draftr v{}", update.version),
                "Verified and staged. Waiting for active work to finish before restarting.".to_owned(),
                false,
            ),
            UpdatePhase::Error(err) => ("Update failed".to_owned(), err.clone(), true),
        };

        setting_row(
            ui,
            p,
            &status_title,
            Some(&status_sub),
            |ui| match &view.update_status.phase {
                UpdatePhase::Checking => {
                    widgets::secondary_btn(ui, p, "Checking…", false);
                }
                UpdatePhase::Available(_) => {
                    if widgets::primary_btn(ui, p, "Update & restart", true).clicked() {
                        actions.push(UiAction::InstallAppUpdate);
                    }
                    if widgets::ghost_btn(ui, p, "Recheck", true).clicked() {
                        actions.push(UiAction::CheckAppUpdates);
                    }
                }
                UpdatePhase::Downloading { .. } => {
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::CancelAppUpdate);
                    }
                }
                UpdatePhase::ReadyToApply { .. } => {
                    widgets::primary_btn(ui, p, "Restarting…", false);
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::CancelAppUpdate);
                    }
                }
                UpdatePhase::Idle | UpdatePhase::UpToDate | UpdatePhase::Error(_) => {
                    if widgets::secondary_btn(ui, p, "Check for updates", true).clicked() {
                        actions.push(UiAction::CheckAppUpdates);
                    }
                }
            },
        );
        if is_err {
            ui.add_space(2.0);
            ui.label(
                RichText::new("Your current Draftr binary was not modified.")
                    .size(11.5)
                    .color(p.rec),
            );
        }
        if let UpdatePhase::Downloading { downloaded, total, .. } = &view.update_status.phase {
            let frac = if *total > 0 {
                (*downloaded as f32 / *total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ui.add_space(6.0);
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_height(6.0)
                    .fill(p.accent),
            );
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let mut auto_check = view.settings.auto_check_updates;
        if setting_toggle_row(
            ui,
            p,
            "Check for updates on launch",
            Some("Quietly checks GitHub Releases on startup and shows a banner when ready."),
            &mut auto_check,
        ) {
            actions.push(UiAction::SetAutoCheckUpdates(auto_check));
        }
    });
}

fn render_system_shortcuts_card(ui: &mut Ui, p: &Palette, view: &UiView<'_>) {
    widgets::frame_titled(ui, p, "Keyboard shortcuts", None, false, |ui| {
        let dictation_key = if view.hotkey_display.is_empty() {
            "Right Ctrl"
        } else {
            view.hotkey_display
        };
        let cmd_key = view
            .settings
            .command_hotkey
            .map_or("Off", Hotkey::label);

        let rows = [
            (dictation_key, "Start or finish dictation"),
            (cmd_key, "Command Mode (edit highlighted text)"),
            ("Esc", "Cancel active recording"),
            ("Ctrl+1 to Ctrl+5", "Switch between pages"),
            ("Ctrl+K", "Open command palette"),
            ("Ctrl+Enter", "Paste active Prompt Lab draft"),
        ];

        for (idx, (key_lbl, desc)) in rows.iter().enumerate() {
            if idx > 0 {
                ui.add_space(5.0);
                widgets::hline_soft(ui, p);
                ui.add_space(5.0);
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(*desc).size(13.0).color(p.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Frame::default()
                        .fill(p.bg)
                        .stroke(Stroke::new(1.0_f32, p.line_soft()))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(*key_lbl)
                                    .size(12.0)
                                    .monospace()
                                    .strong()
                                    .color(p.fg),
                            );
                        });
                });
            });
        }
    });
}

fn render_system_maintenance_card(
    ui: &mut Ui,
    p: &Palette,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Saved files & maintenance", None, false, |ui| {
        setting_row(
            ui,
            p,
            "Clear drafts & recovery",
            Some("Removes saved Prompt Lab drafts, archived drafts, and recovery snapshots."),
            |ui| {
                if state.confirm_clear_drafts {
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        state.confirm_clear_drafts = false;
                    }
                    if widgets::danger_btn(ui, p, "Confirm clear", true).clicked() {
                        state.confirm_clear_drafts = false;
                        actions.push(UiAction::ClearDrafts);
                    }
                } else if widgets::secondary_btn(ui, p, "Clear drafts & recovery", true).clicked() {
                    state.confirm_clear_drafts = true;
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Clear app logs",
            Some("Clears local diagnostic log files written by Draftr."),
            |ui| {
                if state.confirm_clear_logs {
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        state.confirm_clear_logs = false;
                    }
                    if widgets::danger_btn(ui, p, "Confirm clear logs", true).clicked() {
                        state.confirm_clear_logs = false;
                        actions.push(UiAction::ClearLogs);
                    }
                } else if widgets::secondary_btn(ui, p, "Clear app logs", true).clicked() {
                    state.confirm_clear_logs = true;
                }
            },
        );
    });
}

fn render_system_diagnostics_card(
    ui: &mut Ui,
    p: &Palette,
    state: &SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Diagnostics", None, false, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Runtime summary for troubleshooting.")
                    .size(12.5)
                    .color(p.muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let has_diag = !state.diagnostics_summary.trim().is_empty();
                if widgets::ghost_btn(ui, p, "Copy", has_diag).clicked() {
                    actions.push(UiAction::CopyText(
                        state.diagnostics_summary.clone(),
                        "Copied diagnostics",
                    ));
                }
            });
        });
        ui.add_space(6.0);

        let text = if state.diagnostics_summary.trim().is_empty() {
            "No diagnostics available yet."
        } else {
            state.diagnostics_summary.as_str()
        };
        Frame::default()
            .fill(p.bg)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(RichText::new(text).size(12.0).monospace().color(p.muted))
                        .wrap(),
                );
            });
    });
}

// ---------------------------------------------------------------------------
// Interactive Hotkey Picker Modal
// ---------------------------------------------------------------------------

/// Render the centered modal for selecting or capturing a dictation hotkey.
pub fn render_hotkey_modal(
    ctx: &egui::Context,
    p: &Palette,
    state: &mut HotkeyModalState,
    actions: &mut Vec<UiAction>,
) {
    if !state.open {
        return;
    }

    // Live keyboard combo capture while listening
    let mut esc_pressed = false;
    let mut captured_combo: Option<String> = None;
    ctx.input(|i| {
        for ev in &i.events {
            if let Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = *ev
            {
                if key == Key::Escape && modifiers.is_none() {
                    esc_pressed = true;
                    break;
                }
                if state.listening && !state.controller_mode {
                    if let Some(combo) = egui_key_to_hotkey_value(key, modifiers) {
                        captured_combo = Some(combo);
                        break;
                    }
                }
            }
        }
    });

    if esc_pressed {
        actions.push(UiAction::HotkeyModalCancel);
        return;
    }
    if let Some(combo) = captured_combo {
        actions.push(UiAction::HotkeyModalCaptureKey(combo));
    }

    // Translucent backdrop scrim
    let screen = ctx.screen_rect();
    egui::Area::new(Id::new("hotkey_modal_scrim"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(135));
            if resp.clicked() {
                actions.push(UiAction::HotkeyModalCancel);
            }
        });

    let modal_w = (screen.width() - 48.0).clamp(320.0, 440.0);
    egui::Window::new("Change dictation hotkey")
        .id(Id::new("hotkey_picker_modal"))
        .order(Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .frame(
            Frame::default()
                .fill(p.surface)
                .stroke(Stroke::new(1.0_f32, p.line))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(18, 16)),
        )
        .show(ctx, |ui| {
            ui.set_width(modal_w);

            ui.label(
                RichText::new(
                    "Press a keyboard shortcut, pick a preset key, or bind a game controller button.",
                )
                .size(13.0)
                .color(p.muted),
            );
            ui.add_space(10.0);

            // Live capture preview card
            let highlight = state.listening || state.controller_mode;
            let box_border = if highlight { p.accent } else { p.line };
            let box_fill = if highlight {
                blend(p.bg, p.accent, 0.08)
            } else {
                p.bg
            };
            Frame::default()
                .fill(box_fill)
                .stroke(Stroke::new(1.4_f32, box_border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(14, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let preview_text = if state.controller_mode {
                            if state.captured_label.is_empty() {
                                "Press any button on your controller…".to_owned()
                            } else {
                                state.captured_label.clone()
                            }
                        } else if !state.captured_label.is_empty() {
                            state.captured_label.clone()
                        } else if state.listening {
                            "Press a key combination now…".to_owned()
                        } else {
                            "No hotkey selected".to_owned()
                        };
                        ui.label(
                            RichText::new(preview_text)
                                .size(17.0)
                                .strong()
                                .color(p.fg),
                        );
                        ui.add_space(4.0);
                        let sub = if state.controller_mode {
                            "Listening for XInput controller button"
                        } else if state.listening {
                            "Listening for Ctrl / Alt / Shift + key, or F1–F24"
                        } else {
                            "Click Capture keyboard combo to record a custom shortcut"
                        };
                        ui.label(RichText::new(sub).size(11.5).color(p.muted));
                    });
                });

            // Conflict / assessment message
            if !state.warning_message.is_empty() {
                ui.add_space(8.0);
                let warn_col = match state.warning_level.as_str() {
                    "blocked" => p.rec,
                    "warning" => p.amber,
                    "clear" => p.green,
                    _ => p.muted,
                };
                Frame::default()
                    .fill(blend(p.surface, warn_col, 0.14))
                    .stroke(Stroke::new(1.0_f32, warn_col.gamma_multiply(0.6)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(&state.warning_message).size(12.5).color(warn_col));
                    });
            }

            ui.add_space(12.0);
            section_overline(ui, p, "Quick presets");
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for hk in Hotkey::ALL {
                    let id = hotkey_preset_id(hk);
                    let selected = state.captured_value == id;
                    let fill = if selected {
                        blend(p.surface, p.accent, 0.2)
                    } else {
                        p.surface2
                    };
                    let stroke = if selected {
                        Stroke::new(1.2_f32, p.accent)
                    } else {
                        Stroke::new(1.0_f32, p.line)
                    };
                    let btn = egui::Button::new(RichText::new(hk.label()).size(12.5).color(p.fg))
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(7))
                        .min_size(vec2(0.0, 28.0));
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        state.controller_mode = false;
                        actions.push(UiAction::HotkeyModalCaptureKey(id.to_owned()));
                    }
                }
            });

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                let listen_label = if state.listening && !state.controller_mode {
                    "Listening for keys…"
                } else {
                    "Capture keyboard combo"
                };
                if widgets::secondary_btn(ui, p, listen_label, true).clicked() {
                    state.controller_mode = false;
                    state.listening = true;
                }
                let ctrl_label = if state.controller_mode {
                    "Listening for controller…"
                } else {
                    "Use game controller"
                };
                if widgets::secondary_btn(ui, p, ctrl_label, !state.controller_mode).clicked() {
                    actions.push(UiAction::HotkeyModalBeginController);
                }
            });

            ui.add_space(12.0);
            widgets::hline(ui, p);
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_apply =
                        !state.captured_value.is_empty() && state.warning_level != "blocked";
                    if widgets::primary_btn(ui, p, "Use hotkey", can_apply).clicked() {
                        actions.push(UiAction::HotkeyModalApply(state.captured_value.clone()));
                    }
                    ui.add_space(4.0);
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::HotkeyModalCancel);
                    }
                });
            });
        });
}

fn hotkey_preset_id(hotkey: Hotkey) -> &'static str {
    match hotkey {
        Hotkey::RightCtrl => "ctrl_r",
        Hotkey::RightShift => "shift_r",
        Hotkey::RightAlt => "alt_r",
        Hotkey::Pause => "pause",
        Hotkey::ScrollLock => "scroll_lock",
    }
}

fn egui_key_to_hotkey_value(key: Key, modifiers: Modifiers) -> Option<String> {
    let fn_trigger: Option<&'static str> = match key {
        Key::F1 => Some("f1"),
        Key::F2 => Some("f2"),
        Key::F3 => Some("f3"),
        Key::F4 => Some("f4"),
        Key::F5 => Some("f5"),
        Key::F6 => Some("f6"),
        Key::F7 => Some("f7"),
        Key::F8 => Some("f8"),
        Key::F9 => Some("f9"),
        Key::F10 => Some("f10"),
        Key::F11 => Some("f11"),
        Key::F12 => Some("f12"),
        Key::F13 => Some("f13"),
        Key::F14 => Some("f14"),
        Key::F15 => Some("f15"),
        Key::F16 => Some("f16"),
        Key::F17 => Some("f17"),
        Key::F18 => Some("f18"),
        Key::F19 => Some("f19"),
        Key::F20 => Some("f20"),
        Key::F21 => Some("f21"),
        Key::F22 => Some("f22"),
        Key::F23 => Some("f23"),
        Key::F24 => Some("f24"),
        _ => None,
    };

    let mut mods: Vec<&'static str> = Vec::with_capacity(3);
    if modifiers.ctrl || modifiers.command {
        mods.push("ctrl");
    }
    if modifiers.alt {
        mods.push("alt");
    }
    if modifiers.shift {
        mods.push("shift");
    }

    if let Some(f) = fn_trigger {
        if mods.is_empty() {
            return Some(f.to_owned());
        }
        return Some(format!("{}+{f}", mods.join("+")));
    }

    if mods.is_empty() {
        return None;
    }

    let trigger: &'static str = match key {
        Key::A => "a",
        Key::B => "b",
        Key::C => "c",
        Key::D => "d",
        Key::E => "e",
        Key::F => "f",
        Key::G => "g",
        Key::H => "h",
        Key::I => "i",
        Key::J => "j",
        Key::K => "k",
        Key::L => "l",
        Key::M => "m",
        Key::N => "n",
        Key::O => "o",
        Key::P => "p",
        Key::Q => "q",
        Key::R => "r",
        Key::S => "s",
        Key::T => "t",
        Key::U => "u",
        Key::V => "v",
        Key::W => "w",
        Key::X => "x",
        Key::Y => "y",
        Key::Z => "z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::Space => "space",
        Key::Enter => "enter",
        Key::Backspace => "backspace",
        Key::ArrowLeft => "arrow_left",
        Key::ArrowUp => "arrow_up",
        Key::ArrowRight => "arrow_right",
        Key::ArrowDown => "arrow_down",
        Key::PageUp => "page_up",
        Key::PageDown => "page_down",
        Key::End => "end",
        Key::Home => "home",
        Key::Insert => "insert",
        Key::Delete => "delete",
        _ => return None,
    };

    Some(format!("{}+{trigger}", mods.join("+")))
}

pub(crate) fn find_installed_ollama_model<'a>(models: &'a [String], id: &str) -> Option<&'a str> {
    let want = id.trim();
    models
        .iter()
        .map(String::as_str)
        .find(|raw| {
            let m = raw.trim();
            m.eq_ignore_ascii_case(want)
                || m.strip_suffix(":latest")
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(want))
                || want
                    .strip_suffix(":latest")
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(m))
        })
}

#[cfg(test)]
pub(crate) fn is_ollama_model_installed(models: &[String], id: &str) -> bool {
    find_installed_ollama_model(models, id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Settings;
    use crate::ui::ModelStatusSnapshot;

    #[test]
    fn ollama_model_installed_matches_exact_and_latest_tag() {
        let installed = vec!["qwen3.5:4b".to_owned(), "llama3.2:latest".to_owned()];
        assert!(is_ollama_model_installed(&installed, "qwen3.5:4b"));
        assert!(is_ollama_model_installed(&installed, "qwen3.5:4b:latest"));
        assert!(is_ollama_model_installed(&installed, "llama3.2"));
        assert!(!is_ollama_model_installed(&installed, "gemma3:4b"));
    }

    #[test]
    fn voice_formatting_card_renders_ollama_download_buttons_and_emits_install_action() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts.families.insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::WarmCharcoal.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let models = vec!["qwen3.5:2b".to_owned()];
        // `settings.local_model` is defaulted/missing (`"qwen3.5:4b"` not in `view.models`),
        // so it must NOT display a false green "Active" badge instead of "Download".
        let settings = Settings {
            local_model: "qwen3.5:4b".into(),
            ..Settings::default()
        };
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
        let view = UiView {
            page: crate::app::Page::Settings,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &models,
            ollama_available: true,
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
            dictionary: &crate::ui::test_stores().dictionary,
            folders: &crate::ui::test_stores().folders,
            scratchpad: &crate::ui::test_stores().scratchpad,
            tasks_store: &crate::ui::test_stores().tasks_store,
            unified_tasks: &crate::ui::test_stores().unified_tasks,
            transforms: &crate::ui::test_stores().transforms,
            transform_run: &crate::ui::test_stores().transform_run,
            style_profile: &crate::ui::test_stores().style_profile,
            insights_report: &crate::ui::test_stores().insights_report,
            voice_profile: &crate::ui::test_stores().voice_profile,
            voice_profile_cache: &crate::ui::test_stores().voice_profile_cache,
            meeting_templates: &crate::ui::test_stores().meeting_templates,
            meeting_skills: &crate::ui::test_stores().meeting_skills,
            meeting_qa: &crate::ui::test_stores().meeting_qa,
            local_llm_status: &crate::ui::test_stores().local_llm_status,
            installed_local_llm_ids: &crate::ui::test_stores().installed_local_llm_ids,
            vibe_stats: &crate::ui::test_stores().vibe_stats,
            active_call: None,
            tour_registry: &crate::ui::test_stores().tour_registry,
            checklist: &crate::ui::test_stores().checklist,
            mic_quiz: &crate::ui::test_stores().mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
        };

        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_voice_formatting_card(ui, &p, &view, &mut actions);
                    });
                });
            },
        );
        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), egui::Rect::from_min_size(t.pos, t.galley.size())));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect_texts(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect_texts(&c.shape, &mut texts);
        }
        assert!(texts.iter().any(|(t, _)| t == "Recommended Ollama models"));
        assert!(texts.iter().any(|(t, _)| t == "Qwen 3.5 2B"));
        assert!(
            !texts.iter().any(|(t, _)| t == "Active"),
            "Saved-but-uninstalled local_model must show Download rather than a false Active badge"
        );
        let download_rect = texts
            .iter()
            .find(|(t, _)| t == "Download")
            .map(|(_, r)| *r)
            .expect("Download button must render for uninstalled cleanup models");

        let click_pos = download_rect.center();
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
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 900.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_voice_formatting_card(ui, &p, &view, &mut actions);
                        });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::InstallCleanupModel(_))),
            "Clicking Download must emit UiAction::InstallCleanupModel, got {actions:?}"
        );
    }

    #[test]
    fn screen_assistant_settings_render_in_desk_and_compact() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);

        let p = ThemeId::WarmCharcoal.palette();
        let settings = crate::storage::Settings {
            assistant_hotkey: Some(crate::storage::Hotkey::Pause),
            assistant_use_elevenlabs: true,
            cloud_enabled: true,
            ..Default::default()
        };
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
        let view = UiView {
            page: crate::app::Page::Settings,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
            ollama_available: true,
            mics: &[],
            model_status: &model_status,
            update_status: &update_status,
            api_keys_present: (false, false, false),
            elevenlabs_key_present: true,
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
            dictionary: &crate::ui::test_stores().dictionary,
            folders: &crate::ui::test_stores().folders,
            scratchpad: &crate::ui::test_stores().scratchpad,
            tasks_store: &crate::ui::test_stores().tasks_store,
            unified_tasks: &crate::ui::test_stores().unified_tasks,
            transforms: &crate::ui::test_stores().transforms,
            transform_run: &crate::ui::test_stores().transform_run,
            style_profile: &crate::ui::test_stores().style_profile,
            insights_report: &crate::ui::test_stores().insights_report,
            voice_profile: &crate::ui::test_stores().voice_profile,
            voice_profile_cache: &crate::ui::test_stores().voice_profile_cache,
            meeting_templates: &crate::ui::test_stores().meeting_templates,
            meeting_skills: &crate::ui::test_stores().meeting_skills,
            meeting_qa: &crate::ui::test_stores().meeting_qa,
            local_llm_status: &crate::ui::test_stores().local_llm_status,
            installed_local_llm_ids: &crate::ui::test_stores().installed_local_llm_ids,
            vibe_stats: &crate::ui::test_stores().vibe_stats,
            active_call: None,
            tour_registry: &crate::ui::test_stores().tour_registry,
            checklist: &crate::ui::test_stores().checklist,
            mic_quiz: &crate::ui::test_stores().mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
        };
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let mut ui_state = SettingsUiState::default();
        for (w, h) in [(900.0, 1200.0), (450.0, 1600.0)] {
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_general(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect(&c.shape, &mut texts);
            }
            let joined = texts.join("\n");
            assert!(joined.contains("Screen Assistant"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Capture scope"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Assistant engine"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("ELEVENLABS_API_KEY ready"), "w={w} h={h} got:\n{joined}");
        }

        // Also verify Gemini Live view shows Live model row and hides Spoken voice row.
        let mut live_settings = settings.clone();
        live_settings.assistant_provider = PromptProvider::Gemini;
        live_settings.assistant_live_mode = true;
        let live_view = UiView {
            settings: &live_settings,
            api_keys_present: (false, false, true),
            ..view
        };
        for (w, h) in [(900.0, 1200.0), (450.0, 1600.0)] {
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_general(ui, &p, &live_view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect(&c.shape, &mut texts);
            }
            let joined = texts.join("\n");
            assert!(joined.contains("Gemini Live (Instant voice)"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Live voice"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Live model"), "w={w} h={h} got:\n{joined}");
            assert!(!joined.contains("Spoken voice"), "w={w} h={h} got:\n{joined}");
        }
    }
}
