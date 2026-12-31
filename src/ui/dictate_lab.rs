//! Pure-Rust egui screens for Draftr's Dictate and Prompt Lab views.

#[allow(unused_imports)]
use crate::app::Page;
use crate::call_detect::DetectedCall;
use crate::engine::{EngineState, Phase};
use crate::storage::{
    PromptProvider, PromptTarget, Settings, CLAUDE_MODEL_PRESETS, GEMINI_MODEL_PRESETS,
    OPENAI_MODEL_PRESETS,
};
use crate::theme::{blend, Palette};
use crate::tour::{MicQuizState, MicQuizStep, TourRegistry, NOISE_FLOOR_DURATION_SECS};
use crate::ui::{
    look_pages::BoxStyle, widgets, DictateUiState, FloatingAnnotationState, HomeDrawer, LabAssessmentView, LabUiState,
    SettingsSection, UiAction, UiView,
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Key,
    Layout, Margin, Modifiers, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke,
    StrokeKind, TextEdit, Ui, Vec2,
};
use std::collections::VecDeque;

mod home;
mod page;
pub(crate) mod talk;
pub(crate) use page::{page_needs_bar, render_page, render_page_bar};

const DEMO_LIVE_TEXT: &str = "Okay so for the release notes I want three short sections, what changed, what got faster, and what people should try first. Keep it friendly and";
pub const LAB_DRAFT_ID: &str = "lab_draft_editor";
pub const LAB_SAMPLE_PROMPT: &str = "Summarize the key decisions, blockers, and next owners from today's standup into 3 crisp bullets.";
pub const LAB_ANNOTATION_DRAFT_ID: &str = "lab_annotation_draft";
pub const LAB_FLOATING_ANNOTATION_ID: &str = "lab_floating_annotation_note";
pub const LAB_PROJECT_PATH_ID: &str = "lab_project_path_input";
pub const LAB_SAVE_FAV_NAME_ID: &str = "lab_save_fav_name_input";
pub const DICTATE_SANDBOX_ID: &str = "dictate_sandbox_editor";
const LAB_BOTTOM_CTA_BELOW_FOLD_ID: &str = "lab_bottom_cta_below_fold";

#[derive(Clone, Copy)]
struct TopDraftCta {
    has_draft: bool,
    has_fresh_grade: bool,
    is_paste_ready: bool,
    has_actionable_input: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeInfoBanner {
    pub id: &'static str,
    pub title: &'static str,
    pub body: &'static str,
    pub cta_label: &'static str,
}

/// Priority-ordered contextual Home tip / tutorial cards (dismissible via `settings.dismissed_banners`).
pub const HOME_INFO_BANNERS: &[HomeInfoBanner] = &[
    HomeInfoBanner {
        id: "hub_banner_quiet_mic",
        title: "Working around other people?",
        body: "Calibrate Quiet Mode & your mic in 30 seconds so you can dictate softly anywhere.",
        cta_label: "Show me how",
    },
    HomeInfoBanner {
        id: "hub_banner_mcp_cli",
        title: "Connect Claude, Cursor, or Antigravity",
        body: "Search your local meetings, tasks, and notes via Draftr's 0-MB-idle MCP server & CLI.",
        cta_label: "Set up MCP",
    },
    HomeInfoBanner {
        id: "hub_banner_transforms",
        title: "Transforms work anywhere you write",
        body: "Create 1-click rewrite recipes with live diffs and automatic per-app polish.",
        cta_label: "Explore Transforms",
    },
    HomeInfoBanner {
        id: "hub_banner_mouse_controller",
        title: "Dictate with a mouse button or controller",
        body: "Bind side mouse buttons or Xbox triggers alongside your keyboard hotkey.",
        cta_label: "Configure hotkey",
    },
    HomeInfoBanner {
        id: "hub_banner_spotlight_tour",
        title: "Take a 2-minute interactive spotlight tour",
        body: "Walk through every Draftr feature with live highlights.",
        cta_label: "Start tour",
    },
];

pub(crate) fn home_banner_cta_action(id: &str) -> UiAction {
    match id {
        "hub_banner_quiet_mic" => UiAction::MicQuizOpen,
        "hub_banner_mcp_cli" => UiAction::OpenSettingsSection(SettingsSection::Integrations),
        "hub_banner_transforms" => UiAction::GoPage(Page::Transforms),
        "hub_banner_mouse_controller" => UiAction::OpenHotkeyPicker,
        "hub_banner_spotlight_tour" => UiAction::TourStart,
        _ => UiAction::TourStart,
    }
}

/// Returns all non-dismissed Home info banners in strict priority order.
pub(crate) fn visible_home_banners(dismissed: &[String]) -> Vec<&'static HomeInfoBanner> {
    HOME_INFO_BANNERS
        .iter()
        .filter(|b| !dismissed.iter().any(|d| d == b.id))
        .collect()
}

/// Selects the active carousel banner from the priority-ordered non-dismissed list.
/// Resets `active_idx` to `0` when all banners are dismissed or when the previous index
/// falls past the end of the remaining list so dismissals cascade cleanly in priority order.
pub(crate) fn select_active_home_banner(
    dismissed: &[String],
    active_idx: &mut usize,
) -> Option<(&'static HomeInfoBanner, usize, usize)> {
    let visible = visible_home_banners(dismissed);
    if visible.is_empty() {
        *active_idx = 0;
        return None;
    }
    if *active_idx >= visible.len() {
        *active_idx = 0;
    }
    Some((visible[*active_idx], *active_idx, visible.len()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LocalAiStripState {
    LoadedGpu {
        label: String,
        can_unload: bool,
        idle_unload_secs: u64,
    },
    LoadedCpu {
        label: String,
        can_unload: bool,
    },
    ReadyIdle {
        label: String,
        model_name: Option<String>,
    },
    OllamaReady {
        label: String,
        model_name: Option<String>,
    },
    OllamaOfflineInstalled {
        label: String,
    },
    NotInstalled {
        label: String,
    },
}

pub(crate) fn local_ai_strip_state(view: &UiView<'_>) -> LocalAiStripState {
    let st = view.local_llm_status;
    let backend = view.settings.local_ai_backend;
    let sel_id = view.settings.local_ai_model_id.trim();
    let selected_builtin_ready =
        st.runtime_installed && !sel_id.is_empty() && view.installed_local_llm_ids.contains(sel_id);
    let configured_ollama = view.settings.local_model.trim();
    let matched_ollama = (!configured_ollama.is_empty())
        .then(|| super::settings::find_installed_ollama_model(view.models, configured_ollama))
        .flatten();
    if st.running {
        let model_id = st
            .model_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(view.settings.local_ai_model_id.as_str());
        let entry = crate::local_llm::find_catalog_entry(model_id);
        let can_unload = st.in_flight == 0;
        if st.cpu_fallback {
            LocalAiStripState::LoadedCpu {
                label: "Local AI: Loaded (CPU · 0 MB VRAM)".to_owned(),
                can_unload,
            }
        } else if let Some(entry) = entry {
            LocalAiStripState::LoadedGpu {
                label: format!("Local AI: Loaded (~{} MB VRAM)", entry.est_vram_mb),
                can_unload,
                idle_unload_secs: st.idle_unload_secs,
            }
        } else {
            LocalAiStripState::LoadedGpu {
                label: "Local AI: Loaded".to_owned(),
                can_unload,
                idle_unload_secs: st.idle_unload_secs,
            }
        }
    } else if backend != crate::storage::LocalAiBackend::Ollama && selected_builtin_ready {
        let model_name = crate::local_llm::find_catalog_entry(sel_id).map(|e| e.name.to_owned());
        LocalAiStripState::ReadyIdle {
            label: "Local AI: Ready (0 MB VRAM idle)".to_owned(),
            model_name,
        }
    } else if backend != crate::storage::LocalAiBackend::BuiltIn
        && view.ollama_available
        && !view.models.is_empty()
    {
        if let Some(active_model) = matched_ollama {
            LocalAiStripState::OllamaReady {
                label: "Ollama: Ready".to_owned(),
                model_name: Some(active_model.to_owned()),
            }
        } else if backend == crate::storage::LocalAiBackend::Auto
            && st.runtime_installed
            && !view.installed_local_llm_ids.is_empty()
        {
            LocalAiStripState::NotInstalled {
                label: "Selected Built-in AI model missing".to_owned(),
            }
        } else {
            LocalAiStripState::NotInstalled {
                label: if configured_ollama.is_empty() {
                    "No Ollama model selected".to_owned()
                } else {
                    "Selected Ollama model missing".to_owned()
                },
            }
        }
    } else if backend != crate::storage::LocalAiBackend::Ollama
        && st.runtime_installed
        && !view.installed_local_llm_ids.is_empty()
    {
        LocalAiStripState::NotInstalled {
            label: "Selected Built-in AI model missing".to_owned(),
        }
    } else if backend != crate::storage::LocalAiBackend::BuiltIn
        && !view.ollama_available
        && !view.models.is_empty()
    {
        LocalAiStripState::OllamaOfflineInstalled {
            label: format!("Ollama offline · {} installed", view.models.len()),
        }
    } else if backend == crate::storage::LocalAiBackend::Ollama {
        LocalAiStripState::OllamaOfflineInstalled {
            label: if view.ollama_available {
                "Ollama: no models installed".to_owned()
            } else {
                "Ollama offline · no local models".to_owned()
            },
        }
    } else {
        LocalAiStripState::NotInstalled {
            label: "Built-in AI not installed".to_owned(),
        }
    }
}

pub(crate) fn mic_quiz_step_index(step: MicQuizStep) -> usize {
    match step {
        MicQuizStep::NoiseFloor => 0,
        MicQuizStep::WhisperTest => 1,
        MicQuizStep::Recommendations => 2,
    }
}

pub(crate) fn mic_quiz_live_rms(quiz: &MicQuizState, levels: &VecDeque<f32>) -> f32 {
    let from_quiz = if quiz.sampling {
        match quiz.step {
            MicQuizStep::NoiseFloor => quiz.noise_samples.last().copied(),
            MicQuizStep::WhisperTest => quiz.speech_samples.last().copied(),
            MicQuizStep::Recommendations => None,
        }
    } else {
        None
    };
    from_quiz
        .or_else(|| levels.back().copied())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0)
}

/// Maps linear RMS (`0.0..=1.0`) to a perceptual `0.0..=1.0` meter fraction spanning `-60..0 dBFS`.
pub(crate) fn mic_quiz_rms_bar_fraction(rms: f32) -> f32 {
    if rms <= 0.0001 {
        return 0.0;
    }
    let db = 20.0 * rms.clamp(1e-5, 1.0).log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

fn render_assistant_reply_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    reply: &crate::engine::AssistantReply,
    actions: &mut Vec<UiAction>,
) {
    let has_err = reply.error.as_deref().is_some_and(|s| !s.trim().is_empty());
    let border_accent = if has_err { p.rec } else { p.accent };
    Frame::default()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0_f32, blend(p.surface, border_accent, 0.48)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut meta_parts: Vec<String> = Vec::new();
            if !reply.scope_label.trim().is_empty() {
                meta_parts.push(reply.scope_label.trim().to_owned());
            }
            if let Some(app) = reply.app_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let short_app: String = app.chars().take(32).collect();
                meta_parts.push(short_app);
            }
            if !reply.provider_label.trim().is_empty() {
                meta_parts.push(reply.provider_label.trim().to_owned());
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                ui.label(RichText::new("Screen Assistant").size(14.0).strong().color(p.fg));
                for part in &meta_parts {
                    widgets::badge(ui, p, part, Some(border_accent));
                }
            });

            if !reply.question.trim().is_empty() {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("You asked: {}", reply.question.trim()))
                            .size(12.5)
                            .color(p.muted),
                    )
                    .wrap(),
                );
            }

            ui.add_space(6.0);
            if let Some(err) = reply.error.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let err_color = Palette::ensure_text_aa(p.rec, p.card_composite_bg(), p.fg);
                ui.add(egui::Label::new(RichText::new(err).size(13.0).color(err_color)).wrap());
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if widgets::secondary_btn(ui, p, "Open Screen Assistant settings", true).clicked() {
                        actions.push(UiAction::OpenScreenAssistantSettings);
                    }
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        actions.push(UiAction::DismissAssistantReply);
                    }
                });
            } else {
                if reply.incomplete {
                    let warn = Palette::ensure_text_aa(p.amber, p.card_composite_bg(), p.fg);
                    ui.add(
                        egui::Label::new(
                            RichText::new("Stopped early. This answer is incomplete.")
                                .size(12.5)
                                .strong()
                                .color(warn),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                }
                ui.add(
                    egui::Label::new(RichText::new(&reply.answer).size(14.0).color(p.fg))
                        .wrap()
                        .selectable(true),
                );
                if let Some(note) = reply.tts_note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(note).size(12.0).color(p.amber)).wrap());
                }
                ui.add_space(8.0);
                let has_answer = !reply.answer.trim().is_empty();
                let ready = has_answer && !reply.streaming;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if view.assistant_speaking {
                        if widgets::secondary_btn(ui, p, "Stop speaking", true).clicked() {
                            actions.push(UiAction::StopAssistantSpeech);
                        }
                    } else if widgets::secondary_btn(ui, p, "Speak", ready).clicked() {
                        actions.push(UiAction::ReplayAssistantSpeech);
                    }
                    if widgets::secondary_btn(ui, p, "Copy", ready).clicked() {
                        actions.push(UiAction::CopyText(reply.labelled_answer(), "Copied answer"));
                    }
                    if widgets::secondary_btn(ui, p, "To Prompt Lab", ready).clicked() {
                        actions.push(UiAction::SendAssistantToLab);
                    }
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        actions.push(UiAction::DismissAssistantReply);
                    }
                });
            }
        });
}

/// Render the crisp top accent banner when WASAPI read-only call auto-detect spots an active call.
pub fn render_active_call_banner(
    ui: &mut Ui,
    p: &Palette,
    call: &DetectedCall,
    actions: &mut Vec<UiAction>,
) {
    let heading = format!(
        "Active call detected in {} — Start bot-free recording?",
        call.app_name
    );
    let raw_subline = call
        .window_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Captures mic + system audio locally with zero meeting bots.");
    let subline_owned: String = if raw_subline.chars().count() > 56 {
        let clipped: String = raw_subline.chars().take(55).collect();
        format!("{}…", clipped.trim_end())
    } else {
        raw_subline.to_owned()
    };
    let subline = subline_owned.as_str();
    let fill = p.info_banner_fill();
    let border = blend(p.line_soft(), p.accent, if p.dark { 0.65 } else { 0.55 });
    Frame::default()
        .fill(fill)
        .stroke(Stroke::new(1.25_f32, border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (icon_r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                ui.painter().rect_filled(
                    icon_r,
                    CornerRadius::same(7),
                    blend(fill, p.accent, if p.dark { 0.22 } else { 0.16 }),
                );
                widgets::draw_icon(ui.painter(), icon_r.shrink(5.0), widgets::Icon::Meetings, p.accent);
                ui.add_space(6.0);

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (x_rect, x_resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    let x_col = if x_resp.hovered() { p.fg } else { p.muted };
                    if x_resp.hovered() {
                        ui.painter().rect_filled(
                            x_rect,
                            CornerRadius::same(6),
                            blend(fill, p.surface2, 0.7),
                        );
                    }
                    widgets::draw_close_x(ui.painter(), x_rect, x_col);
                    if x_resp
                        .on_hover_text("Dismiss call alert")
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        actions.push(UiAction::CallDismiss);
                    }

                    ui.add_space(4.0);
                    let text_w = ui.available_width().max(120.0);
                    ui.allocate_ui_with_layout(vec2(text_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(text_w);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&heading).size(13.5).strong().color(p.fg),
                            )
                            .wrap(),
                        );
                        ui.add(
                            egui::Label::new(RichText::new(subline).size(12.0).color(p.muted))
                                .wrap(),
                        );
                    });
                });
            });

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if widgets::primary_btn(ui, p, "Record meeting", true).clicked() {
                    actions.push(UiAction::CallRecordNow);
                }
                if widgets::secondary_btn(ui, p, "Snooze 30m", true).clicked() {
                    actions.push(UiAction::CallSnooze30m);
                }
            });
        });
    ui.add_space(10.0);
}

fn paint_carousel_chevron(painter: &egui::Painter, rect: Rect, next: bool, color: Color32) {
    let c = rect.center();
    let dx = 2.6_f32;
    let dy = 3.6_f32;
    let st = Stroke::new(1.4_f32, color);
    if next {
        painter.add(Shape::line(
            vec![
                pos2(c.x - dx * 0.6, c.y - dy),
                pos2(c.x + dx, c.y),
                pos2(c.x - dx * 0.6, c.y + dy),
            ],
            st,
        ));
    } else {
        painter.add(Shape::line(
            vec![
                pos2(c.x + dx * 0.6, c.y - dy),
                pos2(c.x - dx, c.y),
                pos2(c.x + dx * 0.6, c.y + dy),
            ],
            st,
        ));
    }
}

fn home_rail_btn(
    ui: &mut Ui,
    p: &Palette,
    icon: widgets::Icon,
    label: &str,
    active: bool,
    enabled: bool,
    drawer_open: Option<bool>,
) -> Response {
    let font = if active {
        FontId::new(12.0, FontFamily::Name("semibold".into()))
    } else {
        FontId::proportional(12.0)
    };
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, p.fg));
    let chev_w = if drawer_open.is_some() { 14.0 } else { 0.0 };
    let total_w = 8.0 + 13.0 + 5.0 + galley.size().x + chev_w + 8.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, 26.0), sense);
    let hovered = enabled && resp.hovered();
    let bg = if active {
        blend(p.surface2, p.accent, if p.dark { 0.18 } else { 0.12 })
    } else if hovered {
        p.surface2
    } else {
        Color32::TRANSPARENT
    };
    let border = if active {
        Stroke::new(1.0_f32, p.accent)
    } else if hovered {
        Stroke::new(1.0_f32, p.line_soft())
    } else {
        Stroke::NONE
    };
    let sample_bg = if bg == Color32::TRANSPARENT {
        p.card_composite_bg()
    } else {
        bg
    };
    let fg_cand = if !enabled && !active {
        p.disabled_btn_fg()
    } else if active || hovered {
        p.fg
    } else {
        p.muted
    };
    let fg = Palette::ensure_text_aa(fg_cand, sample_bg, p.fg);
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(7), bg);
    }
    if border != Stroke::NONE {
        painter.rect_stroke(rect, CornerRadius::same(7), border, StrokeKind::Inside);
    }
    if enabled && resp.has_focus() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(7),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }
    let icon_rect = Rect::from_center_size(pos2(rect.left() + 8.0 + 6.5, rect.center().y), vec2(13.0, 13.0));
    widgets::draw_icon(painter, icon_rect, icon, if active { p.accent } else { fg });
    painter.galley(
        pos2(rect.left() + 8.0 + 13.0 + 5.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    if let Some(open) = drawer_open {
        let chev_rect = Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(9.0, 9.0));
        widgets::draw_icon(
            painter,
            chev_rect,
            if open {
                widgets::Icon::ChevronUp
            } else {
                widgets::Icon::ChevronDown
            },
            fg,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn home_row_action_btn(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    enabled: bool,
    a11y_label: &str,
) -> Response {
    let font = FontId::proportional(11.5);
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, p.fg));
    let w = (galley.size().x + 18.0).max(46.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 24.0), sense);
    let (fg, fill, stroke) = widgets::icon_action_btn_colors(p, enabled && resp.hovered(), enabled);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), fill);
    painter.rect_stroke(rect, CornerRadius::same(6), stroke, StrokeKind::Inside);
    if enabled && resp.has_focus() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }
    painter.galley(
        pos2(rect.center().x - galley.size().x * 0.5, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, a11y_label));
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn render_slim_tip_cta(ui: &mut Ui, p: &Palette, label: &str) -> Response {
    let font = FontId::new(12.0, FontFamily::Name("semibold".into()));
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, p.accent));
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 4.0, 22.0), Sense::click());
    let painter = ui.painter();
    painter.galley(
        pos2(rect.left() + 2.0, rect.center().y - galley.size().y * 0.5),
        galley,
        p.accent,
    );
    if resp.hovered() {
        painter.line_segment(
            [pos2(rect.left() + 2.0, rect.bottom() - 3.0), pos2(rect.right() - 2.0, rect.bottom() - 3.0)],
            Stroke::new(1.0_f32, p.accent),
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn render_home_info_cards(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    actions: &mut Vec<UiAction>,
) {
    if let Some((banner, idx, total)) =
        select_active_home_banner(&view.settings.dismissed_banners, &mut dictate_ui.active_info_card_idx)
    {
        let fill = p.info_banner_fill();
        let border = p.line_faint();
        let card_resp = Frame::default()
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(11, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let wide = ui.available_width() >= 540.0;
                let render_cycle = |ui: &mut Ui, idx: usize, total: usize, active_idx: &mut usize| {
                    let (next_r, next_resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    if next_resp.hovered() {
                        ui.painter().rect_filled(next_r, CornerRadius::same(5), p.surface2);
                    }
                    if next_resp.has_focus() {
                        ui.painter().rect_stroke(
                            next_r,
                            CornerRadius::same(5),
                            Stroke::new(2.0_f32, p.accent),
                            StrokeKind::Inside,
                        );
                    }
                    paint_carousel_chevron(
                        ui.painter(),
                        next_r,
                        true,
                        if next_resp.hovered() { p.fg } else { p.muted },
                    );
                    next_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Next tip")
                    });
                    if next_resp
                        .on_hover_text("Next tip")
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        *active_idx = (idx + 1) % total;
                    }

                    let (prev_r, prev_resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    if prev_resp.hovered() {
                        ui.painter().rect_filled(prev_r, CornerRadius::same(5), p.surface2);
                    }
                    if prev_resp.has_focus() {
                        ui.painter().rect_stroke(
                            prev_r,
                            CornerRadius::same(5),
                            Stroke::new(2.0_f32, p.accent),
                            StrokeKind::Inside,
                        );
                    }
                    paint_carousel_chevron(
                        ui.painter(),
                        prev_r,
                        false,
                        if prev_resp.hovered() { p.fg } else { p.muted },
                    );
                    prev_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Previous tip")
                    });
                    if prev_resp
                        .on_hover_text("Previous tip")
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        *active_idx = (idx + total - 1) % total;
                    }
                };

                let render_close = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
                    let (x_r, x_resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    if x_resp.hovered() {
                        ui.painter().rect_filled(x_r, CornerRadius::same(5), p.surface2);
                    }
                    if x_resp.has_focus() {
                        ui.painter().rect_stroke(
                            x_r,
                            CornerRadius::same(5),
                            Stroke::new(2.0_f32, p.accent),
                            StrokeKind::Inside,
                        );
                    }
                    widgets::draw_close_x(
                        ui.painter(),
                        x_r,
                        if x_resp.hovered() { p.fg } else { p.muted },
                    );
                    x_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Dismiss tip")
                    });
                    if x_resp
                        .on_hover_text("Dismiss tip")
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        actions.push(UiAction::DismissInfoBanner(banner.id.to_owned()));
                    }
                };

                if wide {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            render_close(ui, actions);
                            if total > 1 {
                                render_cycle(ui, idx, total, &mut dictate_ui.active_info_card_idx);
                            }
                            if render_slim_tip_cta(ui, p, banner.cta_label).clicked() {
                                actions.push(home_banner_cta_action(banner.id));
                            }
                            let text_w = ui.available_width().max(120.0);
                            ui.allocate_ui_with_layout(
                                vec2(text_w, 22.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_max_width(text_w);
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(
                                        RichText::new("TIP")
                                            .size(11.0)
                                            .strong()
                                            .color(p.accent),
                                    );
                                    let tip_line = format!("{} — {}", banner.title, banner.body);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&tip_line)
                                                .size(12.0)
                                                .color(p.muted),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(tip_line);
                                },
                            );
                        });
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            render_close(ui, actions);
                            if total > 1 {
                                render_cycle(ui, idx, total, &mut dictate_ui.active_info_card_idx);
                            }
                            let text_w = ui.available_width().max(100.0);
                            ui.allocate_ui_with_layout(
                                vec2(text_w, 0.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_max_width(text_w);
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(RichText::new("TIP").size(11.0).strong().color(p.accent));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(banner.title).size(12.2).strong().color(p.fg),
                                        )
                                        .wrap(),
                                    );
                                },
                            );
                        });
                    });
                    ui.add_space(3.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                        ui.add(
                            egui::Label::new(RichText::new(banner.body).size(11.8).color(p.muted))
                                .wrap(),
                        );
                        if render_slim_tip_cta(ui, p, banner.cta_label).clicked() {
                            actions.push(home_banner_cta_action(banner.id));
                        }
                    });
                }
            })
            .response;
        view.tour_registry.track("dictate.info_cards", &card_resp);
    } else {
        // Subtle restore link shown only when all Home banners have been dismissed.
        let strip_resp = ui
            .horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let link_resp = ui
                        .add(
                            egui::Label::new(
                                RichText::new("Restore tips").size(11.5).color(p.muted),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Bring back dismissed Home tip cards");
                    link_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Restore tips")
                    });
                    if link_resp.has_focus() {
                        ui.painter().rect_stroke(
                            link_resp.rect.expand(2.0),
                            CornerRadius::same(4),
                            Stroke::new(2.0_f32, p.accent),
                            StrokeKind::Inside,
                        );
                    }
                    if link_resp.hovered() {
                        let r = link_resp.rect;
                        ui.painter().line_segment(
                            [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                            Stroke::new(1.0_f32, p.accent),
                        );
                    }
                    if link_resp.clicked() {
                        dictate_ui.active_info_card_idx = 0;
                        actions.push(UiAction::RestoreAllInfoBanners);
                    }
                });
            })
            .response;
        view.tour_registry.track("dictate.info_cards", &strip_resp);
    }
}

fn has_audio_import_payload(view: &UiView<'_>) -> bool {
    !view.file_import.transcript.trim().is_empty()
        || view.file_import.error.is_some()
        || !view.file_import.status.trim().is_empty()
}

fn resolved_home_drawer(view: &UiView<'_>, dictate_ui: &DictateUiState) -> HomeDrawer {
    if view.file_import.active {
        HomeDrawer::AudioFile
    } else if dictate_ui.active_drawer == HomeDrawer::VoiceTest {
        HomeDrawer::VoiceTest
    } else if dictate_ui.active_drawer == HomeDrawer::AudioFile || has_audio_import_payload(view) {
        HomeDrawer::AudioFile
    } else {
        HomeDrawer::None
    }
}

fn render_voice_rail_toggle(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    voice_open: bool,
) {
    let enabled = !view.file_import.active;
    let voice_resp = home_rail_btn(
        ui,
        p,
        widgets::Icon::Mic,
        "Voice test",
        voice_open,
        enabled,
        Some(voice_open),
    )
    .on_hover_text("Open the local voice test box right on Home")
    .on_disabled_hover_text("Audio transcription in progress");
    if !voice_open {
        view.tour_registry.track("dictate.sandbox", &voice_resp);
    }
    if voice_resp.clicked() && enabled {
        toggle_voice_drawer(dictate_ui, voice_open);
    }
}

fn toggle_voice_drawer(dictate_ui: &mut DictateUiState, open: bool) {
    dictate_ui.active_drawer = if open { HomeDrawer::None } else { HomeDrawer::VoiceTest };
}

fn toggle_audio_drawer(view: &UiView<'_>, dictate_ui: &mut DictateUiState, open: bool, actions: &mut Vec<UiAction>) {
    if open {
        dictate_ui.active_drawer = HomeDrawer::None;
        if has_audio_import_payload(view) {
            actions.push(UiAction::ClearAudioFileImport);
        }
    } else {
        dictate_ui.active_drawer = HomeDrawer::AudioFile;
    }
}

fn render_audio_rail_toggle(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    audio_open: bool,
    actions: &mut Vec<UiAction>,
) {
    let enabled = !view.file_import.active;
    let audio_resp = home_rail_btn(
        ui,
        p,
        widgets::Icon::AudioFile,
        "Audio file",
        audio_open,
        enabled,
        Some(audio_open),
    )
    .on_hover_text("Transcribe a local audio or video file")
    .on_disabled_hover_text("Audio transcription in progress");
    if !audio_open {
        view.tour_registry.track("dictate.audio_drop", &audio_resp);
    }
    if audio_resp.clicked() && enabled {
        toggle_audio_drawer(view, dictate_ui, audio_open, actions);
    }
}

fn screen_capture_notice(view: &UiView<'_>) -> String {
    let s = view.settings;
    let scope = if s.assistant_capture_full_screen { "Full monitor" } else { "Active window" };
    let live = s.assistant_provider == PromptProvider::Gemini && s.assistant_live_mode;
    let engine = if live { "Gemini Live" } else { s.assistant_provider.label() };
    let mut notice = format!("{scope} - {engine}");
    if let Some((warning, _)) = super::provider_warning(s.assistant_provider, s.cloud_enabled, view.api_keys_present) {
        notice.push_str(&format!(" - {warning}"));
    } else if s.assistant_provider != PromptProvider::Local {
        notice.push_str(" - ");
        notice.push_str(super::assistant_capture_disclosure(live));
    } else if !view.ollama_available {
        notice.push_str(" - Check Ollama vision setup");
    }
    if s.assistant_speak_reply && s.assistant_use_elevenlabs && !s.assistant_use_zonos
        && s.cloud_enabled && view.elevenlabs_key_present
        && super::provider_warning(s.assistant_provider, s.cloud_enabled, view.api_keys_present).is_none()
    {
        notice.push_str(if live {
            " If Live fails, ElevenLabs may receive the reply and charge for voice."
        } else {
            " ElevenLabs may receive the reply and charge for voice."
        });
    }
    notice
}

fn render_home_utility_rail(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    can_start: bool,
    recording: bool,
    actions: &mut Vec<UiAction>,
) {
    let strip_state = local_ai_strip_state(view);
    let (anthropic_ok, openai_ok, gemini_ok) = view.api_keys_present;
    let cloud_ready = view.settings.cloud_enabled && (anthropic_ok || openai_ok || gemini_ok);
    let show_ai_state = match &strip_state {
        LocalAiStripState::LoadedGpu { .. } | LocalAiStripState::LoadedCpu { .. } => true,
        LocalAiStripState::OllamaOfflineInstalled { .. } => !cloud_ready,
        LocalAiStripState::NotInstalled { .. } => {
            view.settings.cleanup && !cloud_ready
        }
        LocalAiStripState::ReadyIdle { .. } | LocalAiStripState::OllamaReady { .. } => false,
    };
    let ai_err = view
        .local_llm_status
        .last_error
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let quiet_on = view.settings.quiet_mode;
    let quiet_label = if quiet_on {
        "Quiet Mode: ON"
    } else {
        "Quiet Mode: OFF"
    };
    let show_ask_screen = !view.settings.dictation_only
        && can_start
        && !recording
        && !view.demo_recording
        && !view.meeting_active
        && !view.file_import.active;
    let resolved = resolved_home_drawer(view, dictate_ui);
    let voice_open = resolved == HomeDrawer::VoiceTest;
    let audio_open = resolved == HomeDrawer::AudioFile;

    let render_left_rail_btns = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
        let quiet_resp = home_rail_btn(ui, p, widgets::Icon::Moon, quiet_label, quiet_on, true, None)
            .on_hover_text("Toggle boosted whisper sensitivity for quiet rooms");
        view.tour_registry.track("dictate.quiet", &quiet_resp);
        if quiet_resp.clicked() {
            actions.push(UiAction::SetQuietMode(!quiet_on));
        }

        if home_rail_btn(ui, p, widgets::Icon::Wave, "Calibrate mic", false, true, None)
            .on_hover_text("Calibrate your microphone and Quiet Mode sensitivity")
            .clicked()
        {
            actions.push(UiAction::MicQuizOpen);
        }

        if show_ask_screen
            && home_rail_btn(ui, p, widgets::Icon::Screen, "Ask screen", false, true, None)
                .on_hover_text("Ask about one capture. For Active window, use the shortcut from the other app.")
                .clicked()
        {
            actions.push(UiAction::StartScreenAssistant);
        }
    };

    let wide = ui.available_width() >= 560.0;
    if wide {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            render_left_rail_btns(ui, actions);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                crate::ui::feature_options::render_feature_options_trigger(
                    ui,
                    p,
                    view,
                    crate::ui::FeatureWindow::Home,
                    false,
                    actions,
                );
                render_audio_rail_toggle(ui, p, view, dictate_ui, audio_open, actions);
                render_voice_rail_toggle(ui, p, view, dictate_ui, voice_open);
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
            render_left_rail_btns(ui, actions);
            render_voice_rail_toggle(ui, p, view, dictate_ui, voice_open);
            render_audio_rail_toggle(ui, p, view, dictate_ui, audio_open, actions);
            crate::ui::feature_options::render_feature_options_trigger(
                ui,
                p,
                view,
                crate::ui::FeatureWindow::Home,
                false,
                actions,
            );
        });
    }

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        crate::ui::feature_options::render_engine_quick_chips(
            ui,
            p,
            view,
            crate::ui::FeatureWindow::Home,
            true,
            true,
            actions,
        );
    });

    if show_ask_screen {
        ui.label(RichText::new(format!("Ask screen - {}", screen_capture_notice(view))).size(11.5).color(p.muted));
    }
    if show_ai_state || ai_err.is_some() {
        ui.add_space(7.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);
        if show_ai_state {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
                let dot_color = match &strip_state {
                    LocalAiStripState::LoadedGpu { .. }
                    | LocalAiStripState::OllamaOfflineInstalled { .. } => p.amber,
                    LocalAiStripState::LoadedCpu { .. } => p.green,
                    _ => p.muted,
                };
                draw_status_dot(ui, dot_color, false, view.time_secs);

                match &strip_state {
                    LocalAiStripState::LoadedGpu {
                        label,
                        can_unload,
                        idle_unload_secs,
                    } => {
                        ui.label(RichText::new(label).size(12.5).strong().color(p.fg));
                        let btn = widgets::secondary_btn(ui, p, "Unload GPU", *can_unload)
                            .on_hover_text("Stop local AI worker immediately and free GPU VRAM to 0 MB")
                            .on_disabled_hover_text("Waiting for active local AI request to finish");
                        if btn.clicked() {
                            actions.push(UiAction::UnloadLocalAiNow);
                        }
                        if *idle_unload_secs > 0 {
                            ui.label(
                                RichText::new(format!("auto-unloads after {}s idle", idle_unload_secs))
                                    .size(11.5)
                                    .color(p.faint),
                            );
                        }
                    }
                    LocalAiStripState::LoadedCpu { label, can_unload } => {
                        ui.label(RichText::new(label).size(12.5).strong().color(p.fg));
                        let btn = widgets::secondary_btn(ui, p, "Stop local AI", *can_unload)
                            .on_hover_text("Stop local AI worker process immediately")
                            .on_disabled_hover_text("Waiting for active local AI request to finish");
                        if btn.clicked() {
                            actions.push(UiAction::UnloadLocalAiNow);
                        }
                    }
                    LocalAiStripState::OllamaOfflineInstalled { label } => {
                        ui.label(RichText::new(label).size(12.5).color(p.fg));
                        if widgets::secondary_btn(ui, p, "Voice & AI", true)
                            .on_hover_text("Open Settings -> Voice & AI to switch backend or start Ollama")
                            .clicked()
                        {
                            actions.push(UiAction::OpenSettingsSection(SettingsSection::VoiceAi));
                        }
                    }
                    LocalAiStripState::NotInstalled { label } => {
                        ui.label(RichText::new(label).size(12.5).color(p.muted));
                        if widgets::secondary_btn(ui, p, "Install built-in AI", true)
                            .on_hover_text("Open Settings -> Voice & AI to install zero-setup local AI")
                            .clicked()
                        {
                            actions.push(UiAction::OpenSettingsSection(SettingsSection::VoiceAi));
                        }
                    }
                    LocalAiStripState::ReadyIdle { .. }
                    | LocalAiStripState::OllamaReady { .. } => {}
                }
            });
        }
        if let Some(err) = ai_err {
            if show_ai_state {
                ui.add_space(4.0);
            }
            ui.add(egui::Label::new(RichText::new(err).size(11.5).color(p.rec)).wrap());
        }
    }
}

fn paint_rms_meter(
    ui: &mut Ui,
    p: &Palette,
    live_rms: f32,
    peak_rms: Option<f32>,
    floor_rms: Option<f32>,
    label: &str,
) {
    let frac = mic_quiz_rms_bar_fraction(live_rms);
    let db = if live_rms <= 0.0001 {
        None
    } else {
        Some(20.0 * live_rms.clamp(1e-5, 1.0).log10())
    };

    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0).color(p.muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let readout = match db {
                Some(v) => format!("{v:.0} dBFS"),
                None => "Silent".to_owned(),
            };
            ui.label(
                RichText::new(readout)
                    .font(FontId::monospace(11.5))
                    .color(p.muted),
            );
        });
    });
    ui.add_space(4.0);

    let bar_w = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(vec2(bar_w, 12.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), p.surface2);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, p.line_soft()),
        StrokeKind::Inside,
    );

    if frac > 0.01 {
        let fill_color = if live_rms >= 0.85 {
            p.rec
        } else if live_rms >= 0.02 {
            p.green
        } else {
            p.accent
        };
        let fill_w = (rect.width() * frac).clamp(6.0, rect.width());
        let fill_rect = Rect::from_min_size(rect.min, vec2(fill_w, rect.height()));
        painter.rect_filled(fill_rect, CornerRadius::same(6), fill_color);
    }

    // Optional ambient floor marker
    if let Some(floor) = floor_rms.filter(|v| *v > 0.0001) {
        let fx = rect.left() + rect.width() * mic_quiz_rms_bar_fraction(floor);
        painter.line_segment(
            [pos2(fx, rect.top() + 1.0), pos2(fx, rect.bottom() - 1.0)],
            Stroke::new(1.5_f32, p.muted),
        );
    }

    // Optional speech peak hold marker
    if let Some(peak) = peak_rms.filter(|v| *v > 0.0001) {
        let px = rect.left() + rect.width() * mic_quiz_rms_bar_fraction(peak);
        painter.line_segment(
            [pos2(px, rect.top() + 1.0), pos2(px, rect.bottom() - 1.0)],
            Stroke::new(2.0_f32, p.amber),
        );
    }
}

fn render_mic_quiz_device_picker(
    ui: &mut Ui,
    p: &Palette,
    quiz: &MicQuizState,
    mics: &[String],
    id_salt: &str,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        ui.label(RichText::new("Microphone:").size(12.5).color(p.muted));
        let current = if quiz.selected_mic.trim().is_empty() {
            "System default"
        } else {
            quiz.selected_mic.as_str()
        };
        let combo_w = (ui.max_rect().width() - 96.0).clamp(140.0, 260.0);
        widgets::bounded_combo(ui, id_salt, current, Some(current), combo_w, |ui| {
            if ui
                .selectable_label(quiz.selected_mic.is_empty(), "System default")
                .clicked()
            {
                actions.push(UiAction::MicQuizSelectMic(String::new()));
            }
            for m in mics {
                if ui.selectable_label(quiz.selected_mic == *m, m).clicked() {
                    actions.push(UiAction::MicQuizSelectMic(m.clone()));
                }
            }
        });
        if widgets::ghost_btn(ui, p, "Refresh mics", true).clicked() {
            actions.push(UiAction::RefreshMics);
        }
    });
    if mics.is_empty() {
        ui.add_space(6.0);
        let fill = blend(p.surface, p.amber, if p.dark { 0.14 } else { 0.10 });
        let fg = Palette::ensure_text_aa(p.amber, fill, p.fg);
        Frame::default()
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.amber, 0.55)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new("No microphone found. Connect or enable an input device in Windows, then click Refresh mics.")
                            .size(12.0)
                            .color(fg),
                    )
                    .wrap(),
                );
            });
    }
}

fn render_mic_quiz_progress_segments(
    ui: &mut Ui,
    p: &Palette,
    step: MicQuizStep,
    sampling: bool,
    elapsed_secs: f32,
) {
    let active_idx = mic_quiz_step_index(step);
    let labels = ["1. Room noise", "2. Whisper test", "3. Results"];
    let gap = 8.0_f32;
    let avail_w = ui.available_width().max(180.0);
    let seg_w = ((avail_w - gap * 2.0) / 3.0).max(52.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, label) in labels.iter().enumerate() {
            ui.allocate_ui_with_layout(vec2(seg_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(seg_w);
                let (bar_r, _) = ui.allocate_exact_size(vec2(seg_w, 6.0), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(bar_r, CornerRadius::same(3), p.surface2);
                if i < active_idx {
                    painter.rect_filled(bar_r, CornerRadius::same(3), p.green);
                } else if i == active_idx {
                    let frac = if step == MicQuizStep::NoiseFloor && sampling {
                        (elapsed_secs / NOISE_FLOOR_DURATION_SECS).clamp(0.15, 1.0)
                    } else {
                        1.0
                    };
                    let fill_r = Rect::from_min_size(
                        bar_r.min,
                        vec2((bar_r.width() * frac).max(6.0), bar_r.height()),
                    );
                    painter.rect_filled(fill_r, CornerRadius::same(3), p.accent);
                } else {
                    painter.rect_stroke(
                        bar_r,
                        CornerRadius::same(3),
                        Stroke::new(1.0_f32, p.line_soft()),
                        StrokeKind::Inside,
                    );
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if i < active_idx {
                        let (chk_r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                        widgets::draw_icon(ui.painter(), chk_r, widgets::Icon::Check, p.green);
                    }
                    let text_col = if i == active_idx {
                        p.fg
                    } else if i < active_idx {
                        p.green
                    } else {
                        p.faint
                    };
                    ui.add(
                        egui::Label::new(RichText::new(*label).size(11.0).color(text_col))
                            .truncate(),
                    );
                });
            });
        }
    });
}

/// Interactive 3-step Mic & Quiet-Room Calibration Quiz modal.
pub fn render_mic_quiz_modal(
    ctx: &egui::Context,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    let quiz = view.mic_quiz;
    if !quiz.open {
        return;
    }

    let screen = ctx.screen_rect();
    let modal_w = (screen.width() - 56.0).clamp(236.0, 468.0);
    let body_max_h = (screen.height() - 110.0).clamp(150.0, 480.0);

    // Dimmed full-screen backdrop
    egui::Area::new(egui::Id::new("draftr_mic_quiz_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (bg_rect, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(bg_rect, CornerRadius::ZERO, p.spotlight_scrim());
            if bg_resp.clicked() {
                actions.push(UiAction::MicQuizClose);
            }
        });

    let live_rms = mic_quiz_live_rms(quiz, view.levels);

    egui::Area::new(egui::Id::new("draftr_mic_quiz_modal"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .constrain(true)
        .show(ctx, |ui| {
            ctx.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
            Frame::default()
                .fill(p.surface)
                .stroke(Stroke::new(1.5_f32, p.accent))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(modal_w);
                    ui.set_max_width(modal_w);

                    // Header row
                    ui.horizontal(|ui| {
                        let (icon_r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                        ui.painter().rect_filled(
                            icon_r,
                            CornerRadius::same(7),
                            blend(p.surface, p.accent, if p.dark { 0.22 } else { 0.14 }),
                        );
                        widgets::draw_icon(ui.painter(), icon_r.shrink(5.0), widgets::Icon::Mic, p.accent);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Mic & Quiet-Room Calibration")
                                .size(15.5)
                                .strong()
                                .color(p.fg),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (x_r, x_resp) =
                                ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                            x_resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    "Close microphone calibration",
                                )
                            });
                            if x_resp.hovered() {
                                ui.painter().rect_filled(x_r, CornerRadius::same(6), p.surface2);
                            }
                            if x_resp.has_focus() {
                                ui.painter().rect_stroke(
                                    x_r.expand(1.5),
                                    CornerRadius::same(6),
                                    Stroke::new(2.0_f32, p.accent),
                                    StrokeKind::Outside,
                                );
                            }
                            widgets::draw_close_x(
                                ui.painter(),
                                x_r,
                                if x_resp.hovered() { p.fg } else { p.muted },
                            );
                            if x_resp
                                .on_hover_text("Close calibration")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                actions.push(UiAction::MicQuizClose);
                            }
                        });
                    });

                    ui.add_space(10.0);
                    render_mic_quiz_progress_segments(
                        ui,
                        p,
                        quiz.step,
                        quiz.sampling,
                        quiz.elapsed_secs,
                    );
                    ui.add_space(10.0);
                    widgets::hline_soft(ui, p);
                    ui.add_space(10.0);

                    if let Some(err) = quiz.error.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        let fill = blend(p.surface, p.rec, 0.14);
                        let err_fg = Palette::ensure_text_aa(p.rec, fill, p.fg);
                        Frame::default()
                            .fill(fill)
                            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.rec, 0.55)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(RichText::new(err).size(12.0).color(err_fg))
                                        .wrap(),
                                );
                            });
                        ui.add_space(10.0);
                    }

                    egui::ScrollArea::vertical()
                        .id_salt("draftr_mic_quiz_scroll")
                        .min_scrolled_height(body_max_h.min(380.0))
                        .max_height(body_max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_width(modal_w);
                    match quiz.step {
                            MicQuizStep::NoiseFloor => {
                                ui.label(
                                    RichText::new("Step 1 of 3 · Measure Room Noise")
                                        .size(14.0)
                                        .strong()
                                        .color(p.fg),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new("Stay quiet for 2 seconds so Draftr can sample your ambient room noise floor.")
                                            .size(12.5)
                                            .color(p.muted),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(10.0);
                                render_mic_quiz_device_picker(
                                    ui,
                                    p,
                                    quiz,
                                    view.mics,
                                    "mic_quiz_step1_combo",
                                    actions,
                                );
                                ui.add_space(10.0);
                                paint_rms_meter(
                                    ui,
                                    p,
                                    live_rms,
                                    None,
                                    None,
                                    if quiz.sampling {
                                        "Sampling room noise…"
                                    } else {
                                        "Live mic input"
                                    },
                                );
                                ui.add_space(10.0);

                                if quiz.sampling {
                                    let frac = (quiz.elapsed_secs / NOISE_FLOOR_DURATION_SECS)
                                        .clamp(0.0, 1.0);
                                    let (p_rect, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width().max(120.0), 6.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect_filled(p_rect, CornerRadius::same(3), p.surface2);
                                    let fill_r = Rect::from_min_size(
                                        p_rect.min,
                                        vec2((p_rect.width() * frac).max(6.0), p_rect.height()),
                                    );
                                    ui.painter().rect_filled(fill_r, CornerRadius::same(3), p.accent);
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "Sampling… {:.1}s / {:.0}s",
                                            quiz.elapsed_secs.min(NOISE_FLOOR_DURATION_SECS),
                                            NOISE_FLOOR_DURATION_SECS
                                        ))
                                        .size(12.0)
                                        .color(p.muted),
                                    );
                                } else {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                        if widgets::primary_btn(ui, p, "Measure room noise (2s)", true)
                                            .clicked()
                                        {
                                            actions.push(UiAction::MicQuizStartNoiseFloor);
                                        }
                                        if widgets::ghost_btn(ui, p, "Skip to whisper test", true)
                                            .clicked()
                                        {
                                            actions.push(UiAction::MicQuizStartWhisperTest);
                                        }
                                    });
                                }
                            }
                            MicQuizStep::WhisperTest => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                    ui.label(
                                        RichText::new("Step 2 of 3 · Try Whispering")
                                            .size(14.0)
                                            .strong()
                                            .color(p.fg),
                                    );
                                    widgets::badge(
                                        ui,
                                        p,
                                        &format!("Floor {:.0} dBFS", quiz.noise_floor_db()),
                                        None,
                                    );
                                });
                                ui.add_space(8.0);
                                render_mic_quiz_device_picker(
                                    ui,
                                    p,
                                    quiz,
                                    view.mics,
                                    "mic_quiz_step2_combo",
                                    actions,
                                );
                                ui.add_space(10.0);

                                // Interactive try-whispering prompt box
                                Frame::default()
                                    .fill(p.info_banner_fill())
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        blend(p.line_soft(), p.accent, 0.42),
                                    ))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(
                                                    "Speak softly into your chosen microphone and read this line aloud:",
                                                )
                                                .size(12.0)
                                                .color(p.muted),
                                            )
                                            .wrap(),
                                        );
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(
                                                    "\"Send the design notes to Alex before noon and remind me to review the pull request.\"",
                                                )
                                                .size(13.5)
                                                .strong()
                                                .color(p.fg),
                                            )
                                            .wrap(),
                                        );
                                    });

                                ui.add_space(10.0);
                                paint_rms_meter(
                                    ui,
                                    p,
                                    live_rms,
                                    (quiz.speech_peak_rms > 0.0).then_some(quiz.speech_peak_rms),
                                    Some(quiz.noise_floor_rms),
                                    if quiz.sampling {
                                        "Live voice level (peak marked)"
                                    } else {
                                        "Voice level"
                                    },
                                );
                                if quiz.speech_peak_rms > 0.0 {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "Peak: {:.0} dBFS · Signal-to-noise: {:.0} dB",
                                            quiz.speech_peak_db(),
                                            quiz.snr_db()
                                        ))
                                        .size(11.5)
                                        .color(p.muted),
                                    );
                                }
                                ui.add_space(10.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                    if !quiz.sampling {
                                        if widgets::primary_btn(ui, p, "Start whisper test", true)
                                            .clicked()
                                        {
                                            actions.push(UiAction::MicQuizStartWhisperTest);
                                        }
                                    } else if widgets::primary_btn(
                                        ui,
                                        p,
                                        "Finish & see recommendation",
                                        true,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::MicQuizFinishWhisperTest);
                                    }
                                    if widgets::ghost_btn(ui, p, "Re-measure noise", true).clicked()
                                    {
                                        actions.push(UiAction::MicQuizStartNoiseFloor);
                                    }
                                });
                            }
                            MicQuizStep::Recommendations => {
                                ui.label(
                                    RichText::new("Step 3 of 3 · Recommended Setup")
                                        .size(14.0)
                                        .strong()
                                        .color(p.fg),
                                );
                                ui.add_space(8.0);

                                let rec_mic = if quiz.selected_mic.trim().is_empty() {
                                    "System default microphone"
                                } else {
                                    quiz.selected_mic.as_str()
                                };
                                let quiet_badge = if quiz.recommended_quiet_mode {
                                    ("Quiet Mode: ON", p.accent)
                                } else {
                                    ("Quiet Mode: OFF (Standard)", p.green)
                                };
                                let summary_text = if quiz.recommendation_summary.trim().is_empty()
                                {
                                    if quiz.recommended_quiet_mode {
                                        "Quiet Mode ON is recommended for crisp low-volume dictation."
                                    } else {
                                        "Standard dictation mode is recommended for your microphone level."
                                    }
                                } else {
                                    quiz.recommendation_summary.as_str()
                                };

                                Frame::default()
                                    .fill(p.surface2)
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        blend(p.line_soft(), quiet_badge.1, 0.5),
                                    ))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                            ui.label(
                                                RichText::new("Microphone:")
                                                    .size(12.5)
                                                    .color(p.muted),
                                            );
                                            ui.label(
                                                RichText::new(rec_mic)
                                                    .size(12.5)
                                                    .strong()
                                                    .color(p.fg),
                                            );
                                        });
                                        ui.add_space(6.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                            ui.label(
                                                RichText::new("Mode:")
                                                    .size(12.5)
                                                    .color(p.muted),
                                            );
                                            widgets::badge(
                                                ui,
                                                p,
                                                quiet_badge.0,
                                                Some(quiet_badge.1),
                                            );
                                        });
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "Noise floor: {:.0} dBFS · Speech peak: {:.0} dBFS · SNR: {:.0} dB",
                                                quiz.noise_floor_db(),
                                                quiz.speech_peak_db(),
                                                quiz.snr_db()
                                            ))
                                            .font(FontId::monospace(11.5))
                                            .color(p.muted),
                                        );
                                        ui.add_space(8.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(summary_text).size(12.5).color(p.fg),
                                            )
                                            .wrap(),
                                        );
                                    });

                                ui.add_space(12.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                    if widgets::primary_btn(ui, p, "Apply recommended setup", true)
                                        .clicked()
                                    {
                                        actions.push(UiAction::MicQuizApplyRecommendations);
                                    }
                                    if widgets::secondary_btn(ui, p, "Retest", true).clicked() {
                                        actions.push(UiAction::MicQuizStartNoiseFloor);
                                    }
                                    if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                                        actions.push(UiAction::MicQuizClose);
                                    }
                                });
                            }
                        }
                    });
                });
        });
}

/// Render the Dictate landing page.
#[allow(clippy::too_many_arguments)]
pub fn render_dictate(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    show_how: &mut bool,
    recent_open: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    if !view.settings.dictation_only {
        if let Some(call) = view.active_call {
            render_active_call_banner(ui, p, call, actions);
        }
    }

    let rec_err = view.snap.recording_error.trim();
    if !rec_err.is_empty() {
        Frame::default()
            .fill(blend(p.surface, p.rec, if p.dark { 0.14 } else { 0.09 }))
            .stroke(Stroke::new(1.0_f32, blend(p.surface, p.rec, 0.55)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(rec_err).size(13.0).strong().color(p.rec),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if widgets::secondary_btn(ui, p, "Capture Options", true).clicked() {
                        actions.push(UiAction::OpenFeatureOptions {
                            window: crate::ui::FeatureWindow::Home,
                            home_tab: Some(crate::ui::HomeOptionsTab::Capture),
                            highlight: Some("home.capture"),
                        });
                    }
                    if widgets::secondary_btn(ui, p, "Calibrate mic", true).clicked() {
                        actions.push(UiAction::MicQuizOpen);
                    }
                    if widgets::ghost_btn(ui, p, "Refresh mics", true).clicked() {
                        actions.push(UiAction::RefreshMics);
                    }
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        actions.push(UiAction::ClearRecordingError);
                    }
                });
            });
        ui.add_space(10.0);
    }
    if let Some(state) = &dictate_ui.permissions {
        super::permission_notice::card(ui, p, state, &dictate_ui.key_trouble, actions);
    }

    let recording = view.snap.phase == Phase::Recording || view.demo_recording;
    let working = !recording && view.snap.phase == Phase::Working;
    let loading = !recording && !working && matches!(view.snap.engine, EngineState::Loading);
    let unavailable = !recording && !working && matches!(view.snap.engine, EngineState::Unavailable(_));
    let can_start = !working
        && !loading
        && !unavailable
        && !view.file_import.active
        && !view.meeting_active
        && !view.model_status.benchmark_active;

    if view.settings.effective_look() != crate::look_style::Look::Original {
        let now = home::Now { recording, working, loading, unavailable, can_start };
        return home::render(ui, p, view, dictate_ui, show_how, recent_open, now, actions);
    }

    let compact_home = ui.available_width() < 540.0;
    let card_gap = if compact_home { 10.0 } else { 14.0 };
    let hero_margin = if compact_home {
        Margin::symmetric(14, 11)
    } else {
        Margin::symmetric(16, 13)
    };

    // Tier 1: Unified tactile voice instrument deck + integrated bottom utility rail
    widgets::machined_bezel_frame(
        ui,
        p,
        recording,
        true,
        hero_margin,
        |ui| {
            render_hero_details(
                ui, p, view, dictate_ui, recording, working, loading, unavailable, can_start, show_how, actions,
            );
            ui.add_space(9.0);
            widgets::hline_soft(ui, p);
            ui.add_space(7.0);
            render_home_utility_rail(ui, p, view, dictate_ui, can_start, recording, actions);
        },
    );

    if !view.retained.is_empty() || view.clipboard_recovery {
        ui.add_space(card_gap);
        if std::mem::take(&mut dictate_ui.kept.scroll_to_review) {
            ui.scroll_to_cursor(Some(Align::Min));
        }
        render_clipboard_recovery_banner(ui, p, view, actions);
        render_kept(ui, p, view, &mut dictate_ui.kept, actions);
    }

    // Live provisional / surgical Matrix-cipher polishing transcript box.
    if recording || dictate_ui.polishing_active {
        ui.add_space(card_gap);
        render_live_transcript(ui, p, view, dictate_ui, actions);
    }

    if !view.settings.dictation_only {
        if let Some(reply) = view.assistant_reply {
            ui.add_space(card_gap);
            render_assistant_reply_card(ui, p, view, reply, actions);
        }
    }

    // Inline expandable drawers (driven by single source of truth `resolved_home_drawer`)
    match resolved_home_drawer(view, dictate_ui) {
        HomeDrawer::VoiceTest => {
            ui.add_space(card_gap);
            render_dictate_sandbox_drawer(ui, p, view, dictate_ui, actions);
        }
        HomeDrawer::AudioFile => {
            ui.add_space(card_gap);
            render_file_import_drawer(ui, p, view, dictate_ui, actions);
        }
        HomeDrawer::None => {}
    }

    // Tier 2: Open Recent dictations directly on the Blueprint canvas
    ui.add_space(card_gap);
    render_recent_section(ui, p, view, recent_open, actions);

    // Tier 3: Conditional Suggested vocabulary strip & slim 1-line tip footer
    if !view.settings.dictation_only && !view.vocab_suggestions.is_empty() {
        ui.add_space(card_gap);
        render_suggested_vocabulary_card(ui, p, view, actions);
    }

    if !view.settings.dictation_only {
        ui.add_space(card_gap);
        render_home_info_cards(ui, p, view, dictate_ui, actions);
    }
}

fn render_clipboard_recovery_banner(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    if view.clipboard_recovery {
        Frame::default()
            .fill(blend(p.surface, p.amber, 0.12))
            .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Previous clipboard available")
                        .size(13.5)
                        .strong()
                        .color(p.amber),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Draftr saved your earlier clipboard before pasting a dictation.")
                        .size(12.5)
                        .color(p.muted),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::secondary_btn(ui, p, "Restore previous clipboard", true).clicked() {
                        actions.push(UiAction::RestoreClipboard);
                    }
                    if widgets::ghost_btn(ui, p, "Keep current clipboard", true).clicked() {
                        actions.push(UiAction::DiscardClipboard);
                    }
                });
            });
        ui.add_space(12.0);
    }
}

fn render_kept(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    kept: &mut super::KeptState,
    actions: &mut Vec<UiAction>,
) {
    let total = view.retained.len();
    if total == 0 || total != kept.ids.len() {
        return;
    }
    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.line_faint()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{total} kept")).strong().color(p.fg));
                let label = if kept.open { "Collapse" } else { "Review all" };
                if widgets::secondary_btn(ui, p, label, true).clicked() {
                    kept.open = !kept.open;
                    kept.confirm = false;
                    kept.selected.clear();
                }
                if kept.open && !kept.confirm && !kept.selected.is_empty() {
                    let label = format!("Remove selected ({})…", kept.selected.len());
                    if widgets::ghost_btn(ui, p, &label, true).clicked() {
                        kept.confirm = true;
                    }
                }
            });
            if !kept.open {
                if kept.ids.iter().any(|id| id & (1 << 63) == 0) || kept.unsaved {
                    ui.label(RichText::new("Temporary text here. Save a copy before quitting.").color(p.fg));
                }
                return;
            }
            ui.add_space(6.0);
            if kept.confirm {
                ui.label(RichText::new(format!("Remove {} from Kept?", kept.selected.len())).strong().color(p.fg));
                ui.label(RichText::new("A temporary item may be your only copy. History stays unchanged.").color(p.fg));
            } else {
                ui.label(RichText::new("Copy leaves the item here. Save temporary text before quitting.").color(p.fg));
            }
            for (&id, (text, reason)) in kept.ids.iter().zip(view.retained) {
                let mut selected = kept.selected.contains(&id);
                if kept.confirm && !selected {
                    continue;
                }
                ui.push_id(("kept", id, kept.confirm), |ui| {
                    ui.add_space(7.0);
                    widgets::hline_soft(ui, p);
                    ui.add_space(6.0);
                    let tag = super::kept_label(id);
                    if !kept.confirm {
                        ui.horizontal_wrapped(|ui| {
                            let kind = if id & (1 << 63) == 0 { "Temporary" } else { "Writing" };
                            if ui.checkbox(&mut selected, RichText::new(format!("{tag} · {kind}")).strong().color(p.fg)).changed() {
                                if selected {
                                    kept.selected.push(id);
                                } else {
                                    kept.selected.retain(|other| *other != id);
                                }
                            }
                            if widgets::secondary_btn(ui, p, "Copy", !view.clipboard_recovery).clicked() {
                                actions.push(UiAction::CopyKept(id));
                            }
                            if !view.settings.dictation_only && widgets::ghost_btn(ui, p, "Move to Writing", true).clicked() {
                                actions.push(UiAction::MoveKept(id));
                            }
                        });
                    } else {
                        ui.label(RichText::new(tag).strong().color(p.fg));
                    }
                    if !reason.is_empty() {
                        ui.add(egui::Label::new(RichText::new(reason).color(p.muted)).wrap());
                    }
                    ui.add(egui::Label::new(RichText::new(text).size(14.0).color(p.fg)).wrap());
                });
            }
            if kept.confirm {
                ui.add_space(10.0);
                ui.push_id(("confirm-kept", &kept.selected), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if widgets::primary_btn(ui, p, "Keep items", true).clicked() {
                            kept.confirm = false;
                        }
                        if widgets::secondary_btn(ui, p, "Remove selected", kept.confirm).clicked() {
                            actions.push(UiAction::RemoveKept(kept.selected.clone()));
                        }
                    });
                });
            }
        });
}

fn render_hotkey_keycap(ui: &mut Ui, p: &Palette, hotkey_text: &str, actions: &mut Vec<UiAction>) {
    let max_w = ui.available_width().max(120.0);
    let resp = widgets::shortcut_well(
        ui,
        p,
        hotkey_text,
        widgets::KeycapStyle::STANDARD,
        Some(max_w),
    )
    .on_hover_text(format!("Click to change Dictate & Paste hotkey ({hotkey_text})"));
    if resp.clicked() {
        actions.push(UiAction::OpenHotkeyPicker);
    }
}

#[allow(dead_code)]
fn render_clean_hotkey_keycap(
    ui: &mut Ui,
    p: &Palette,
    clean_hotkey_raw: &str,
    actions: &mut Vec<UiAction>,
) {
    let clean_label = crate::winput::hotkey_label(clean_hotkey_raw);
    let max_w = ui.available_width().max(120.0);
    let resp = widgets::shortcut_well(
        ui,
        p,
        &clean_label,
        widgets::KeycapStyle::STANDARD,
        Some(max_w),
    )
    .on_hover_text(format!(
        "Dictate, Clean & Paste hotkey ({clean_label}) — click to change"
    ));
    if resp.clicked() {
        actions.push(UiAction::OpenCleanHotkeyPicker);
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn hero_ready_status(
    p: &Palette,
    view: &UiView<'_>,
) -> (&'static str, Color32, bool, Option<&'static str>) {
    if !view.settings.cleanup {
        return ("ready, local speech", p.green, false, None);
    }
    let (anthropic_ok, openai_ok, gemini_ok) = view.api_keys_present;
    let cloud_ready = view.settings.cloud_enabled && (anthropic_ok || openai_ok || gemini_ok);
    if cloud_ready {
        return ("ready, cloud AI", p.green, false, None);
    }
    match local_ai_strip_state(view) {
        LocalAiStripState::LoadedGpu { .. }
        | LocalAiStripState::LoadedCpu { .. }
        | LocalAiStripState::ReadyIdle { .. }
        | LocalAiStripState::OllamaReady { .. } => ("ready, local AI", p.green, false, None),
        LocalAiStripState::OllamaOfflineInstalled { .. } => (
            "ready, AI off",
            p.muted,
            false,
            Some("Ollama is not running. Local speech and basic formatting still work; start Ollama or adjust Settings -> Voice & AI for AI cleanup."),
        ),
        LocalAiStripState::NotInstalled { .. } => (
            "ready, AI off",
            p.muted,
            false,
            Some("No local or cloud cleanup AI is active. Local speech and basic formatting still work; set one up in Settings -> Voice & AI."),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
/// Without any speech model, setup is the way out. With one, the settings say what is wrong with it.
fn speech_fix_btn(ui: &mut Ui, p: &Palette, missing: bool, actions: &mut Vec<UiAction>) {
    if missing {
        if widgets::primary_btn(ui, p, "Set up speech", true).clicked() {
            actions.push(UiAction::SetUpSpeech);
        }
    } else if widgets::secondary_btn(ui, p, "Open Voice & AI", true).clicked() {
        actions.push(UiAction::OpenSettingsSection(SettingsSection::VoiceAi));
    }
}

fn render_hero_details(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &DictateUiState,
    recording: bool,
    working: bool,
    loading: bool,
    unavailable: bool,
    can_start: bool,
    show_how: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let humanist = FontFamily::Name("humanist".into());
    // Keep Command Mode and Screen Assistant on their own existing controls.
    if recording && dictate_ui.recording_mode == crate::engine::RecordingMode::Dictation {
        let (mode, hint) = if dictate_ui.voice_test {
            let dest = if view.settings.dictation_only {
                "Finish adds this test to Recent on Home. Discard (Esc) cancels this recording."
            } else {
                "Finish adds this test to Home and History. Discard (Esc) cancels this recording."
            };
            ("Voice test", dest)
        } else if dictate_ui.hands_free {
            ("Hands-free", "Tap your hotkey again to finish. Discard (Esc) cancels this recording.")
        } else {
            ("Listening", "Release your hotkey to finish. Discard (Esc) cancels this recording.")
        };
        ui.push_id(("home-recording", view.snap.generation), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 6.0);
                let finish = widgets::primary_btn(ui, p, "Finish", true);
                view.tour_registry.track("dictate.puck", &finish);
                if finish.clicked() {
                    actions.push(UiAction::FinishDictation);
                }
                if widgets::danger_btn(ui, p, "Discard", true).clicked() {
                    actions.push(UiAction::CancelDictation);
                }
                draw_status_dot(ui, p.rec, true, view.time_secs);
                ui.label(RichText::new(mode).strong().color(p.fg));
                if let Some(started) = view.snap.started {
                    let secs = started.elapsed().as_secs();
                    ui.label(RichText::new(format!("{}:{:02}", secs / 60, secs % 60)).monospace().color(p.fg));
                }
                widgets::hero_bars(ui, p, view.levels, true, view.time_secs);
            });
            ui.add_space(5.0);
            ui.add(egui::Label::new(RichText::new(hint).size(widgets::type_scale::BODY).color(p.muted)).wrap());
        });
        return;
    }
    let mic_off = !recording && !working && !loading && !unavailable && dictate_ui.mic_off();
    let no_mic = !recording && !working && !loading && !unavailable && !mic_off && view.mics.is_empty();
    let saved_mic = view.settings.microphone.trim();
    let missing_saved_mic = !recording
        && !working
        && !loading
        && !unavailable
        && !no_mic
        && !mic_off
        && !saved_mic.is_empty()
        && !view.mics.iter().any(|m| m == saved_mic);
    let can_start_hero = can_start && !no_mic && !mic_off && !missing_saved_mic;

    let headline = if recording {
        "Listening"
    } else if working {
        "Working…"
    } else if loading {
        "Getting ready…"
    } else if unavailable && dictate_ui.speech_missing {
        "Speech isn't set up yet"
    } else if unavailable {
        "Speech unavailable"
    } else if mic_off {
        "Microphone is off"
    } else if no_mic {
        "No microphone found"
    } else if missing_saved_mic {
        "Selected microphone unavailable"
    } else {
        "Ready when you are"
    };

    let (status_text, status_color, pulse, status_hint) = if recording {
        ("listening", p.rec, true, None)
    } else if working {
        ("working", p.amber, false, None)
    } else if loading {
        ("loading", p.amber, false, None)
    } else if unavailable {
        ("unavailable", p.rec, false, None)
    } else if mic_off {
        ("mic off", p.amber, false, Some("macOS has to allow the microphone first. The message above has the button for it."))
    } else if no_mic {
        ("no microphone", p.amber, false, Some("Connect or enable a microphone in Windows, then click Refresh mics."))
    } else if missing_saved_mic {
        ("mic unavailable", p.amber, false, Some("Your chosen microphone is disconnected. Choose another in Settings -> General."))
    } else if dictate_ui.keys_off() {
        ("shortcut off", p.amber, false, Some("macOS has to allow your shortcut first. The message above shows how."))
    } else {
        hero_ready_status(p, view)
    };

    let hotkey_text = if view.hotkey_display.trim().is_empty() {
        "Right Ctrl"
    } else {
        view.hotkey_display
    };

    let subtitle = if recording {
        if dictate_ui.hands_free {
            format!("Click stop or tap {hotkey_text} to finish. Esc cancels.")
        } else {
            format!("Release {hotkey_text} to finish. Esc cancels.")
        }
    } else if working {
        if view.snap.status.trim().is_empty() {
            "Turning your speech into tidy text.".to_owned()
        } else {
            view.snap.status.clone()
        }
    } else if loading {
        "Loading local speech engine…".to_owned()
    } else if unavailable && dictate_ui.speech_missing {
        "Draftr needs one speech model to write what you say. Setup picks one for your language.".to_owned()
    } else if let EngineState::Unavailable(reason) = &view.snap.engine {
        if reason.trim().is_empty() {
            "Speech engine unavailable. Check Settings -> Voice & AI.".to_owned()
        } else {
            format!("Speech engine unavailable ({reason}). Check Settings -> Voice & AI.")
        }
    } else if mic_off {
        "Draftr can hear you as soon as macOS allows the microphone.".to_owned()
    } else if no_mic {
        "Connect or enable a microphone in Windows, then click Refresh mics or open General Settings.".to_owned()
    } else if missing_saved_mic {
        format!("Saved microphone \"{saved_mic}\" is not connected. Open General Settings to pick another or click Refresh mics.")
    } else if dictate_ui.keys_off() {
        "Press the mic to talk here. Your shortcut works once macOS allows it.".to_owned()
    } else if view.settings.dictation_only {
        "Click a text box in another app, then hold your shortcut. Test here with the mic. Finish saves to Recent on Home. Discard cancels.".to_owned()
    } else {
        "Click a text box in another app, then hold your shortcut. Test here with the mic. Finish saves to History. Discard cancels.".to_owned()
    };

    let (puck_tip, puck_disabled_tip) = match puck_tips(view, recording, loading, unavailable, no_mic, missing_saved_mic) {
        (tip, _) if mic_off => (tip, "macOS has to allow the microphone first."),
        tips => tips,
    };

    let wide_stage = ui.available_width() >= 560.0;
    if wide_stage {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let puck = widgets::puck_record_btn(ui, p, recording, recording || can_start_hero)
                .on_hover_text(puck_tip)
                .on_disabled_hover_text(puck_disabled_tip);
            view.tour_registry.track("dictate.puck", &puck);
            if puck.clicked() {
                if recording {
                    actions.push(UiAction::FinishDictation);
                } else if can_start_hero {
                    actions.push(UiAction::StartDictation);
                }
            }

            let right_reserve = if recording { 222.0 } else { 152.0 };
            let center_w = (ui.available_width() - right_reserve).max(180.0);
            ui.allocate_ui_with_layout(vec2(center_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(center_w);
                ui.set_max_width(center_w);
                ui.label(
                    RichText::new(headline)
                        .font(FontId::new(22.0, humanist.clone()))
                        .color(p.fg),
                );
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(RichText::new(&subtitle).size(widgets::type_scale::BODY).color(p.muted)).wrap(),
                );
                if unavailable {
                    ui.add_space(6.0);
                    speech_fix_btn(ui, p, dictate_ui.speech_missing, actions);
                } else if no_mic || missing_saved_mic {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        if widgets::secondary_btn(ui, p, "Open General Settings", true).clicked() {
                            actions.push(UiAction::OpenSettingsSection(SettingsSection::General));
                        }
                        if widgets::ghost_btn(ui, p, "Refresh mics", true).clicked() {
                            actions.push(UiAction::RefreshMics);
                        }
                    });
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    render_hotkey_keycap(ui, p, hotkey_text, actions);
                    if recording && widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::CancelDictation);
                    }
                    if widgets::disclosure_btn(ui, p, "How it works", *show_how, 12.5, false, p.accent).clicked() {
                        *show_how = !*show_how;
                    }
                });
            });

            let right_w = ui.available_width().max(80.0);
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::right_to_left(Align::Center), |ui| {
                ui.set_width(right_w);
                ui.set_max_width(right_w);
                ui.spacing_mut().item_spacing.x = 8.0;
                let status_lbl = ui.label(RichText::new(status_text).size(12.0).color(p.muted));
                if let Some(tip) = status_hint {
                    status_lbl.on_hover_text(tip);
                }
                draw_status_dot(ui, status_color, pulse, view.time_secs);
                if recording {
                    if let Some(started) = view.snap.started {
                        let secs = started.elapsed().as_secs();
                        ui.label(
                            RichText::new(format!("{}:{:02}", secs / 60, secs % 60))
                                .font(FontId::monospace(widgets::type_scale::MONO))
                                .color(p.rec),
                        );
                    }
                    widgets::hero_bars(ui, p, view.levels, true, view.time_secs);
                }
            });
        });
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let puck = widgets::puck_record_btn(ui, p, recording, recording || can_start_hero)
                .on_hover_text(puck_tip)
                .on_disabled_hover_text(puck_disabled_tip);
            view.tour_registry.track("dictate.puck", &puck);
            if puck.clicked() {
                if recording {
                    actions.push(UiAction::FinishDictation);
                } else if can_start_hero {
                    actions.push(UiAction::StartDictation);
                }
            }
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(headline)
                        .font(FontId::new(20.0, humanist))
                        .color(p.fg),
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    draw_status_dot(ui, status_color, pulse, view.time_secs);
                    let status_lbl = ui.label(RichText::new(status_text).size(12.0).color(p.muted));
                    if let Some(tip) = status_hint {
                        status_lbl.on_hover_text(tip);
                    }
                    if recording {
                        if let Some(started) = view.snap.started {
                            let secs = started.elapsed().as_secs();
                            ui.label(
                                RichText::new(format!("{}:{:02}", secs / 60, secs % 60))
                                    .font(FontId::monospace(12.0))
                                    .color(p.rec),
                            );
                        }
                    }
                });
            });
        });
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(&subtitle).size(12.5).color(p.muted)).wrap());
        if unavailable {
            ui.add_space(6.0);
            speech_fix_btn(ui, p, dictate_ui.speech_missing, actions);
        } else if no_mic || missing_saved_mic {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if widgets::secondary_btn(ui, p, "Open General Settings", true).clicked() {
                    actions.push(UiAction::OpenSettingsSection(SettingsSection::General));
                }
                if widgets::ghost_btn(ui, p, "Refresh mics", true).clicked() {
                    actions.push(UiAction::RefreshMics);
                }
            });
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            render_hotkey_keycap(ui, p, hotkey_text, actions);
            if recording && widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                actions.push(UiAction::CancelDictation);
            }
            if widgets::disclosure_btn(ui, p, "How it works", *show_how, 12.5, false, p.accent).clicked() {
                *show_how = !*show_how;
            }
            if recording {
                widgets::hero_bars(ui, p, view.levels, true, view.time_secs);
            }
        });
    }

    if *show_how {
        ui.add_space(10.0);
        render_how_it_works(ui, p, hotkey_text);
    }
}

/// What the round button does, and why it can't right now.
fn puck_tips(
    view: &UiView<'_>,
    recording: bool,
    loading: bool,
    unavailable: bool,
    no_mic: bool,
    missing_saved_mic: bool,
) -> (&'static str, &'static str) {
    let puck_tip = if recording {
        "Finish this recording"
    } else if view.settings.dictation_only {
        "Start a voice test. Finish saves it to Recent on Home. Discard cancels it."
    } else {
        "Start a voice test. Finish saves it to History. Discard cancels it."
    };
    let puck_disabled_tip = if view.file_import.active {
        "Wait for audio file transcription to finish or press Esc to cancel"
    } else if view.meeting_active {
        "Finish or stop the active meeting recording first"
    } else if view.model_status.benchmark_active {
        "Wait for the speech benchmark to finish"
    } else if loading {
        "Speech engine is loading…"
    } else if unavailable {
        "Speech unavailable. Check Settings → Voice & AI."
    } else if no_mic {
        "No microphone found. Connect a mic and click Refresh mics."
    } else if missing_saved_mic {
        "Selected microphone is disconnected. Choose another in Settings → General."
    } else {
        "Finish the current operation first"
    };
    (puck_tip, puck_disabled_tip)
}

fn render_how_it_works(ui: &mut Ui, p: &Palette, hotkey_text: &str) {
    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, p.line_faint()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(if cfg!(windows) {
                    format!("Hold {hotkey_text} to talk or double tap for hands-free listening. Tap once to finish with AI cleanup, twice for plain text, or Esc to discard. Triple tap when idle to open the Lantern Action Pill.")
                } else { format!(
                    "Click in Notepad or another text box. Hold {hotkey_text} and release to finish, or tap {hotkey_text} to start and tap again to finish. Press Esc while recording to discard. Say \"scratch that\" to undo the last phrase, \"new paragraph\" for a paragraph break, or set up Voice Snippets in Dictionary to expand spoken shortcuts."
                ) })
                .size(12.5)
                .line_height(Some(19.0))
                .color(p.muted),
            );
        });
}

fn render_live_transcript(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &DictateUiState,
    actions: &mut Vec<UiAction>,
) {
    let polishing = dictate_ui.polishing_active;
    let card_title = if polishing {
        "Local AI polishing · live cipher"
    } else {
        "Recording transcript · provisional"
    };
    widgets::frame_titled(
        ui,
        p,
        card_title,
        None,
        true,
        |ui| {
            let live_note_clean: String = view
                .snap
                .live_note
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let has_note = !live_note_clean.is_empty();
            let note_galley = has_note.then(|| {
                ui.painter().layout_no_wrap(
                    live_note_clean.clone(),
                    FontId::proportional(12.0),
                    p.muted,
                )
            });
            let note_w = note_galley.as_ref().map_or(0.0, |g| g.size().x);
            let amber_aa = Palette::ensure_text_aa(p.amber, p.card_composite_bg(), p.fg);
            let row_left = ui.cursor().left();
            let row_top = ui.cursor().top();
            let row_w = ui.available_width();
            let row_right = row_left + row_w;
            let inline_note_fits = has_note
                && note_w <= (row_w * 0.40).max(72.0)
                && (row_w - 24.0 - (note_w + 14.0)) >= 120.0;
            let mut hint_bottom = row_top;
            ui.horizontal_top(|ui| {
                ui.set_max_width(row_w);
                let (ico_rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                let phase = if polishing {
                    crate::matrix_polish::PolishVisualPhase::Polishing
                } else {
                    crate::matrix_polish::PolishVisualPhase::Listening
                };
                crate::matrix_polish::paint_polishing_icon(
                    ui.painter(),
                    ico_rect.center(),
                    6.5,
                    phase,
                    view.time_secs,
                    p.green,
                    amber_aa,
                );
                let hint = if polishing {
                    "Polishing edited spans in place — pastes immediately when ready."
                } else {
                    "Provisional. Final text is generated when you finish."
                };
                let hint_col = if polishing { amber_aa } else { p.faint };
                let note_reserve = if inline_note_fits { note_w + 14.0 } else { 0.0 };
                let hint_w = (row_right - ui.cursor().left() - note_reserve).max(80.0);
                let resp = ui.allocate_ui_with_layout(
                    vec2(hint_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_max_width(hint_w);
                        ui.add(egui::Label::new(RichText::new(hint).size(12.0).color(hint_col)).wrap());
                    },
                );
                hint_bottom = resp.response.rect.bottom();
            });
            if inline_note_fits {
                if let Some(galley) = note_galley {
                    let note_x = (row_right - galley.size().x).max(row_left);
                    let note_clip = Rect::from_min_max(
                        pos2(row_left, row_top - 2.0),
                        pos2(row_right, hint_bottom.max(row_top + galley.size().y) + 2.0),
                    );
                    ui.painter()
                        .with_clip_rect(note_clip)
                        .galley(pos2(note_x, row_top), galley, p.muted);
                }
            } else if has_note {
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(&live_note_clean).size(12.0).color(p.muted)).wrap());
            }
            ui.add_space(8.0);
            Frame::default()
                .fill(p.surface2)
                .stroke(Stroke::new(1.0_f32, if polishing { p.amber } else { p.line_faint() }))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt("dictate_live_transcript")
                        .min_scrolled_height(76.0)
                        .max_height(180.0)
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let live_text = if !view.snap.live_text.is_empty() {
                                Some(view.snap.live_text.as_str())
                            } else if view.demo_recording {
                                Some(DEMO_LIVE_TEXT)
                            } else {
                                None
                            };

                            if let Some(text) = live_text {
                                if polishing {
                                    let amber_aa = Palette::ensure_text_aa(p.amber, p.surface2, p.fg);
                                    let mut job = egui::text::LayoutJob::default();
                                    let spans = crate::matrix_polish::build_surgical_spans(
                                        text,
                                        &dictate_ui.live_clean_stream,
                                        view.time_secs,
                                    );
                                    for span in spans {
                                        let fmt = if span.scrambling {
                                            egui::TextFormat {
                                                font_id: FontId::monospace(15.5),
                                                color: amber_aa,
                                                ..Default::default()
                                            }
                                        } else {
                                            egui::TextFormat {
                                                font_id: FontId::proportional(16.0),
                                                color: p.fg,
                                                ..Default::default()
                                            }
                                        };
                                        job.append(&span.text, 0.0, fmt);
                                    }
                                    ui.add(egui::Label::new(job).wrap());
                                } else {
                                    ui.label(
                                        RichText::new(text)
                                            .size(16.0)
                                            .line_height(Some(23.0))
                                            .color(p.fg),
                                    );
                                }
                            } else if polishing {
                                ui.label(
                                    RichText::new("Polishing...")
                                        .italics()
                                        .size(15.0)
                                        .color(p.muted),
                                );
                            } else if !view.settings.live_preview {
                                ui.label(
                                    RichText::new("Live preview is off. Turn it on in Settings -> General.")
                                        .italics()
                                        .size(15.0)
                                        .color(p.faint),
                                );
                                ui.add_space(6.0);
                                if widgets::secondary_btn(ui, p, "Open General Settings", true)
                                    .clicked()
                                {
                                    actions.push(UiAction::OpenSettingsSection(
                                        SettingsSection::General,
                                    ));
                                }
                            } else {
                                ui.label(
                                    RichText::new(if crate::models::shows_live_words(&view.model_status.active_speech_id) {
                                        "Words appear here a couple of seconds after you start speaking…"
                                    } else {
                                        "Words appear when you finish, or in parts if you speak for longer."
                                    })
                                        .italics()
                                        .size(15.0)
                                        .color(p.faint),
                                );
                            }
                        });
                });
        },
    );
}

fn render_drawer_header(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    help: Option<&str>,
    close_tip: Option<&str>,
) -> bool {
    let mut closed = false;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(tip) = close_tip {
                let (x_r, x_resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                if x_resp.hovered() {
                    ui.painter().rect_filled(x_r, CornerRadius::same(6), p.surface2);
                }
                if x_resp.has_focus() {
                    ui.painter().rect_stroke(
                        x_r,
                        CornerRadius::same(6),
                        Stroke::new(2.0_f32, p.accent),
                        StrokeKind::Inside,
                    );
                }
                widgets::draw_close_x(
                    ui.painter(),
                    x_r,
                    if x_resp.hovered() { p.fg } else { p.muted },
                );
                x_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip)
                });
                if x_resp
                    .on_hover_text(tip)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    closed = true;
                }
            }
            let left_w = ui.available_width().max(100.0);
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_max_width(left_w);
                widgets::label_with_help(ui, p, title, 13.5, true, help);
            });
        });
    });
    closed
}

fn render_dictate_sandbox_drawer(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    actions: &mut Vec<UiAction>,
) {
    let sandbox_id = egui::Id::new(DICTATE_SANDBOX_ID);
    let focused = ui.ctx().memory(|m| m.has_focus(sandbox_id));
    let sandbox_help = if view.settings.dictation_only {
        "Dictating on Home lands here cleanly for quick mic testing."
    } else {
        "Dictating on Home lands here cleanly without altering Prompt Lab."
    };
    let border = if focused { p.accent } else { p.line_soft() };
    let resp = Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if render_drawer_header(
                ui,
                p,
                "Voice test monitor",
                Some(sandbox_help),
                Some("Close voice test monitor"),
            ) {
                dictate_ui.active_drawer = HomeDrawer::None;
            }
            ui.add_space(6.0);
            let sandbox_hint = if view.settings.dictation_only {
                "Speak here to test your mic. Finished tests stay in Draftr (Recent on Home) without pasting elsewhere."
            } else {
                "Speak here to test your mic. Finished tests stay in Draftr (Recent on Home and History) without pasting elsewhere."
            };
            ui.add(
                TextEdit::multiline(&mut dictate_ui.sandbox_text)
                    .id(sandbox_id)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8))
                    .hint_text(sandbox_hint),
            );
            let has_text = !dictate_ui.sandbox_text.trim().is_empty();
            if has_text {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if widgets::ghost_btn(ui, p, "Clear", true).clicked() {
                            actions.push(UiAction::ClearDictateSandbox);
                        }
                        if widgets::secondary_btn(ui, p, "Copy", true).clicked() {
                            actions.push(UiAction::CopyText(
                                dictate_ui.sandbox_text.clone(),
                                "Copied test text",
                            ));
                        }
                    });
                });
            }
        })
        .response;
    view.tour_registry.track("dictate.sandbox", &resp);
}

fn render_file_import_drawer(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    actions: &mut Vec<UiAction>,
) {
    let fi = view.file_import;
    let formats_help = format!(
        "Supported formats: {} — drop a file onto this window or click Open audio file.",
        crate::file_import::supported_extensions_display()
    );
    let border = if fi.active { p.accent } else { p.line_soft() };
    let resp = Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let close_tip = (!fi.active).then_some("Close audio file drawer");
            if render_drawer_header(ui, p, "Transcribe audio file", Some(&formats_help), close_tip) {
                dictate_ui.active_drawer = HomeDrawer::None;
                if has_audio_import_payload(view) {
                    actions.push(UiAction::ClearAudioFileImport);
                }
            }
            ui.add_space(6.0);
            if fi.active {
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                    let status = if fi.status.trim().is_empty() {
                        format!("Transcribing {}…", fi.file_name)
                    } else {
                        fi.status.clone()
                    };
                    ui.add(egui::Label::new(RichText::new(status).size(13.0).color(p.fg)).wrap());
                });
                ui.add_space(6.0);
                let frac = fi.progress.clamp(0.0, 1.0);
                let pct_label = if frac <= 0.01 {
                    "Transcribing…".to_owned()
                } else {
                    format!("{}%", (frac * 100.0).round() as u32)
                };
                let pct_font = FontId::monospace(11.5);
                let pct_galley = ui.fonts(|f| f.layout_no_wrap(pct_label, pct_font, p.muted));
                let label_w = pct_galley.size().x;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let bar_w = (ui.available_width() - label_w - 12.0).max(40.0);
                    let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, 6.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(bar_rect, CornerRadius::same(3), p.surface2);
                    if frac > 0.0 {
                        let fill = Rect::from_min_size(
                            bar_rect.min,
                            vec2((bar_rect.width() * frac).max(6.0), bar_rect.height()),
                        );
                        painter.rect_filled(fill, CornerRadius::same(3), p.accent);
                    }
                    ui.label(pct_galley);
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if widgets::danger_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::CancelAudioFileImport);
                    }
                    ui.label(RichText::new("Esc to cancel").size(11.5).color(p.faint));
                });
                if !fi.transcript.trim().is_empty() {
                    ui.add_space(8.0);
                    Frame::default()
                        .fill(p.surface2)
                        .stroke(Stroke::new(1.0_f32, p.line_faint()))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::vertical()
                                .id_salt("dictate_file_import_live")
                                .max_height(110.0)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&fi.transcript).size(13.0).color(p.fg),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                });
                        });
                }
                return;
            }

            let busy = view.snap.phase != Phase::Idle
                || view.meeting_active
                || view.meeting_summarizing
                || matches!(
                    view.snap.engine,
                    EngineState::Loading | EngineState::Unavailable(_)
                )
                || view.model_status.benchmark_active;
            let can_open_file = !busy && !dictate_ui.file_picker_open;
            let disabled_reason = if dictate_ui.file_picker_open {
                "Audio file picker is already open"
            } else if view.meeting_active {
                "Finish or stop the active meeting recording first"
            } else if view.meeting_summarizing {
                "Wait for the meeting summary to finish, or cancel it"
            } else if view.model_status.benchmark_active {
                "Wait for the speech benchmark to finish"
            } else if matches!(view.snap.engine, EngineState::Loading) {
                "Wait for the local speech engine to finish loading"
            } else if matches!(view.snap.engine, EngineState::Unavailable(_)) {
                "Speech unavailable. Check Settings → Voice & AI."
            } else {
                "Wait for the current dictation or cleanup to finish"
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if widgets::secondary_btn(ui, p, "Open audio file…", can_open_file)
                    .on_disabled_hover_text(disabled_reason)
                    .clicked()
                {
                    actions.push(UiAction::OpenAudioFilePicker);
                }
                ui.add(
                    egui::Label::new(
                        RichText::new("or drop audio file here")
                            .size(12.0)
                            .color(p.faint),
                    )
                    .wrap(),
                );
            });

            if let Some(err) = &fi.error {
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new(err).size(12.5).color(p.rec)).wrap());
            } else if !fi.status.trim().is_empty() {
                ui.add_space(6.0);
                let meta = if fi.file_name.trim().is_empty() {
                    fi.status.clone()
                } else {
                    format!("{} — {}", fi.file_name, fi.status)
                };
                ui.add(egui::Label::new(RichText::new(meta).size(12.5).color(p.muted)).wrap());
            }

            if !fi.transcript.trim().is_empty() {
                if fi.incomplete && !fi.active {
                    ui.label(RichText::new(crate::file_import::INCOMPLETE_WARNING).strong().color(p.fg));
                }
                ui.add_space(8.0);
                Frame::default()
                    .fill(p.surface2)
                    .stroke(Stroke::new(1.0_f32, p.line_faint()))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .id_salt("dictate_file_import_result")
                            .max_height(150.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&fi.transcript).size(13.5).color(p.fg),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                    });
                ui.add_space(8.0);
                let actions_ready = !fi.active;
                let busy_tip = "Wait for transcription to finish or click Cancel.";
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    if widgets::primary_btn(ui, p, "Copy", actions_ready)
                        .on_disabled_hover_text(busy_tip)
                        .clicked()
                    {
                        actions.push(UiAction::CopyAudioImport);
                    }
                    if !view.settings.dictation_only {
                        if widgets::secondary_btn(ui, p, "Send to Lab", actions_ready)
                            .on_disabled_hover_text(busy_tip)
                            .clicked()
                        {
                            actions.push(UiAction::SendAudioImportToLab);
                        }
                        if widgets::secondary_btn(ui, p, "Send to Rewrite", actions_ready)
                            .on_disabled_hover_text(busy_tip)
                            .clicked()
                        {
                            actions.push(UiAction::SendAudioImportToTransforms);
                        }
                        if widgets::secondary_btn(ui, p, "Save to Meetings", actions_ready)
                            .on_hover_text("Saves text without speaker turns and starts a local summary when available.")
                            .on_disabled_hover_text(busy_tip)
                            .clicked()
                        {
                            actions.push(UiAction::SaveAudioImportToMeetings);
                        }
                        if widgets::secondary_btn(ui, p, "Save to Scratchpad", actions_ready)
                            .on_disabled_hover_text(busy_tip)
                            .clicked()
                        {
                            actions.push(UiAction::SaveAudioImportToScratchpad);
                        }
                    }
                    if widgets::ghost_btn(ui, p, "Clear", actions_ready)
                        .on_disabled_hover_text(busy_tip)
                        .clicked()
                    {
                        dictate_ui.active_drawer = HomeDrawer::None;
                        actions.push(UiAction::ClearAudioFileImport);
                    }
                });
            } else if fi.error.is_some() || !fi.status.trim().is_empty() {
                ui.add_space(6.0);
                if widgets::ghost_btn(ui, p, "Clear", !fi.active)
                    .on_disabled_hover_text("Wait for transcription to finish or click Cancel.")
                    .clicked()
                {
                    dictate_ui.active_drawer = HomeDrawer::None;
                    actions.push(UiAction::ClearAudioFileImport);
                }
            }
        })
        .response;
    view.tour_registry.track("dictate.audio_drop", &resp);
}

fn render_suggested_vocabulary_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if render_slim_tip_cta(ui, p, "Open Dictionary").clicked() {
                        actions.push(UiAction::GoPage(Page::Dictionary));
                    }
                    if !view.settings.vocab_dismissed.is_empty()
                        && widgets::ghost_btn(ui, p, "Reset dismissed", true)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Restore previously dismissed vocabulary suggestions")
                            .clicked()
                    {
                        actions.push(UiAction::ClearDismissedVocab);
                    }
                    let left_w = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 22.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_max_width(left_w);
                            ui.label(
                                RichText::new("Suggested vocabulary")
                                    .size(12.5)
                                    .strong()
                                    .color(p.fg),
                            );
                        },
                    );
                });
            });
            ui.add_space(5.0);
            render_vocab_chips(ui, p, view.vocab_suggestions, actions);
        });
}

/// Renders atomic, non-breaking suggestion pills wrapped cleanly into explicit horizontal rows.
fn render_vocab_chips(
    ui: &mut Ui,
    p: &Palette,
    words: &[String],
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width().max(120.0);
    let gap_x = 6.0_f32;
    let gap_y = 6.0_f32;
    let chip_h = 26.0_f32;
    let font = FontId::proportional(12.5);
    let btn_font = FontId::proportional(13.0);
    let max_text_w = (avail_w - 56.0).max(20.0);

    // Measure and clip every pill once so long tokens never collide with `+` / `×` controls
    let measured: Vec<(&String, bool, std::sync::Arc<egui::Galley>, f32)> = words
        .iter()
        .map(|w| {
            let full = ui.fonts(|f| f.layout_no_wrap(w.clone(), font.clone(), p.fg));
            if full.size().x <= max_text_w {
                let chip_w = (full.size().x + 56.0).min(avail_w);
                (w, false, full, chip_w)
            } else {
                let mut chars: Vec<char> = w.chars().collect();
                let mut truncated_galley = None;
                while !chars.is_empty() {
                    chars.pop();
                    let cand = format!("{}…", chars.iter().collect::<String>());
                    let g = ui.fonts(|f| f.layout_no_wrap(cand, font.clone(), p.fg));
                    if g.size().x <= max_text_w || chars.is_empty() {
                        truncated_galley = Some(g);
                        break;
                    }
                }
                let galley = truncated_galley.unwrap_or_else(|| {
                    ui.fonts(|f| f.layout_no_wrap("…".to_owned(), font.clone(), p.fg))
                });
                let chip_w = (galley.size().x + 56.0).min(avail_w);
                (w, true, galley, chip_w)
            }
        })
        .collect();

    let mut rows: Vec<Vec<(&String, bool, std::sync::Arc<egui::Galley>, f32)>> = Vec::new();
    let mut cur_row: Vec<(&String, bool, std::sync::Arc<egui::Galley>, f32)> = Vec::new();
    let mut cur_w = 0.0_f32;
    for item in measured {
        let needed = if cur_row.is_empty() { item.3 } else { gap_x + item.3 };
        if !cur_row.is_empty() && cur_w + needed > avail_w {
            rows.push(std::mem::take(&mut cur_row));
            cur_w = 0.0;
        }
        cur_w += if cur_row.is_empty() { item.3 } else { gap_x + item.3 };
        cur_row.push(item);
    }
    if !cur_row.is_empty() {
        rows.push(cur_row);
    }

    for (r_idx, row) in rows.into_iter().enumerate() {
        if r_idx > 0 {
            ui.add_space(gap_y);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap_x;
            for (word, truncated, galley, chip_w) in row {
                let (rect, _) = ui.allocate_exact_size(vec2(chip_w, chip_h), Sense::hover());
                let add_rect = Rect::from_min_size(
                    egui::pos2(rect.right() - 44.0, rect.top()),
                    vec2(20.0, chip_h),
                );
                let dismiss_rect = Rect::from_min_size(
                    egui::pos2(rect.right() - 24.0, rect.top()),
                    vec2(20.0, chip_h),
                );
                if truncated {
                    let word_rect = Rect::from_min_max(
                        rect.min,
                        egui::pos2(add_rect.left(), rect.bottom()),
                    );
                    ui.interact(
                        word_rect,
                        ui.make_persistent_id(("vocab_word", word)),
                        Sense::hover(),
                    )
                    .on_hover_text(word);
                }
                let add_resp = ui
                    .interact(add_rect, ui.make_persistent_id(("vocab_add", word)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Add to vocabulary");
                let add_lbl = format!("Add {word} to vocabulary");
                add_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &add_lbl)
                });
                let dismiss_resp = ui
                    .interact(dismiss_rect, ui.make_persistent_id(("vocab_no", word)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Dismiss suggestion");
                let dismiss_lbl = format!("Dismiss {word}");
                dismiss_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &dismiss_lbl)
                });

                let hovered = add_resp.hovered() || dismiss_resp.hovered();
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    CornerRadius::same(99),
                    if hovered { blend(p.surface2, p.accent, 0.10) } else { p.surface2 },
                );
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(99),
                    Stroke::new(1.0_f32, if hovered { p.accent.gamma_multiply(0.75) } else { p.line }),
                    StrokeKind::Inside,
                );
                if add_resp.has_focus() {
                    painter.rect_stroke(
                        add_rect.shrink(1.0),
                        CornerRadius::same(4),
                        Stroke::new(2.0_f32, p.accent),
                        StrokeKind::Inside,
                    );
                }
                if dismiss_resp.has_focus() {
                    painter.rect_stroke(
                        dismiss_rect.shrink(1.0),
                        CornerRadius::same(4),
                        Stroke::new(2.0_f32, p.accent),
                        StrokeKind::Inside,
                    );
                }
                // Word text
                let text_x = rect.left() + 10.0;
                painter.galley(
                    egui::pos2(text_x, rect.center().y - galley.size().y * 0.5),
                    galley,
                    p.fg,
                );
                // '+' action
                let plus_col = if add_resp.hovered() { p.fg } else { p.accent };
                painter.text(add_rect.center(), Align2::CENTER_CENTER, "+", btn_font.clone(), plus_col);
                // '×' action
                let x_col = if dismiss_resp.hovered() { p.rec } else { p.muted };
                painter.text(dismiss_rect.center(), Align2::CENTER_CENTER, "×", btn_font.clone(), x_col);

                if add_resp.clicked() {
                    actions.push(UiAction::AcceptVocabSuggestion(word.clone()));
                }
                if dismiss_resp.clicked() {
                    actions.push(UiAction::DismissVocabSuggestion(word.clone()));
                }
            }
        });
    }
}

fn render_recent_source_badge_icon(ui: &mut Ui, p: &Palette, icon: widgets::Icon) {
    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), p.surface2);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, p.line_soft()),
        StrokeKind::Inside,
    );
    widgets::draw_icon(ui.painter(), rect.shrink(4.0), icon, p.accent);
}

fn render_recent_meta_line(
    ui: &mut Ui,
    p: &Palette,
    entry: &crate::storage::HistoryEntry,
    time: &str,
) {
    let (source_label, badge): (Option<&str>, Option<(&str, Option<Color32>)>) =
        if entry.kind == "file_import" {
            (Some("Local import"), Some(("Audio file", Some(p.accent))))
        } else if entry.outcome == "voice test" {
            (Some("Home monitor"), Some(("Voice test", None)))
        } else {
            let trimmed = entry.app_name.trim();
            ((!trimmed.is_empty()).then_some(trimmed), None)
        };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
        ui.label(
            RichText::new(time)
                .font(FontId::monospace(11.5))
                .color(p.faint),
        );
        if let Some(src) = source_label {
            ui.add(
                egui::Label::new(RichText::new(format!("· {src}")).size(11.5).color(p.faint))
                    .truncate(),
            )
            .on_hover_text(src);
        }
        if let Some((badge_lbl, tint)) = badge {
            widgets::badge(ui, p, badge_lbl, tint);
        }
    });
}

fn render_recent_section(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    recent_open: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let max_recent = if view.settings.dictation_only { 8 } else { 6 };
    let count_badge = (!view.history.is_empty()).then(|| format!("{} shown", view.history.len().min(max_recent)));

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if widgets::disclosure_btn(ui, p, "Recent", *recent_open, 14.5, true, p.fg).clicked() {
            *recent_open = !*recent_open;
        }
        if let Some(badge) = count_badge.as_deref() {
            widgets::badge(ui, p, badge, None);
        }
        if !view.settings.dictation_only {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if render_slim_tip_cta(ui, p, "All history").clicked() {
                    actions.push(UiAction::GoInsightsTab(crate::ui::InsightsTab::History));
                }
            });
        }
    });

    if view.history.is_empty() {
        ui.add_space(4.0);
        let hk = if view.hotkey_display.trim().is_empty() {
            "Right Ctrl"
        } else {
            view.hotkey_display
        };
        ui.add(
            egui::Label::new(
                RichText::new(format!("Nothing yet. Press {hk} and say something."))
                    .size(12.5)
                    .color(p.muted),
            )
            .wrap(),
        );
        return;
    }

    if !*recent_open {
        return;
    }

    ui.add_space(6.0);
    let stored_icons = crate::storage::cached_app_icons();
    let icon_map = widgets::build_app_icon_map(view.history, &stored_icons);
    let wide_rows = ui.available_width() >= 540.0;
    for (idx, entry) in view.history.iter().rev().take(max_recent).enumerate() {
        if idx > 0 {
            widgets::hline(ui, p);
        }
        let text = entry.text();
        let clipped = if entry.outcome == "audio file (partial)" {
            format!("Incomplete - {}", clip_text(text, 160))
        } else {
            clip_text(text, 180)
        };
        let time = short_time(&entry.when);
        let key = entry.app_name.trim().to_ascii_lowercase();
        let app_icon = icon_map
            .get(&key)
            .copied()
            .or_else(|| entry.app_icon.as_deref().filter(|s| !s.is_empty()));

        let bg_idx = ui.painter().add(Shape::Noop);
        let row_resp = Frame::default()
            .inner_margin(Margin::symmetric(8, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if wide_rows {
                    let actions_reserve = if view.settings.dictation_only { 60.0 } else { 142.0 };
                    let middle_w = (ui.available_width() - 22.0 - actions_reserve - 20.0).max(120.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if !entry.app_name.trim().is_empty() {
                            widgets::app_icon(ui, p, &entry.app_name, app_icon, 22.0);
                        } else if entry.kind == "file_import" {
                            render_recent_source_badge_icon(ui, p, widgets::Icon::AudioFile);
                        } else {
                            render_recent_source_badge_icon(ui, p, widgets::Icon::Mic);
                        }

                        ui.allocate_ui_with_layout(
                            vec2(middle_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(middle_w);
                                ui.set_max_width(middle_w);
                                render_recent_meta_line(ui, p, entry, time);
                                widgets::delivery_hint(ui, p, &entry.outcome);
                                ui.add_space(2.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&clipped)
                                            .size(13.5)
                                            .line_height(Some(19.0))
                                            .color(p.fg),
                                    )
                                    .wrap(),
                                );
                            },
                        );

                        let a11y_snip = clip_text(text, 36);
                        let write_a11y = format!("To Writing: {a11y_snip}");
                        let copy_a11y = format!("Copy: {a11y_snip}");
                        let can_write = !view.transform_run.running;
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if !view.settings.dictation_only
                                && home_row_action_btn(ui, p, "To Writing", can_write, &write_a11y)
                                    .on_hover_text("Edit a copy in Rewrite. Your previous draft stays in Kept.")
                                    .on_disabled_hover_text("Wait for the current Rewrite edit to finish.")
                                    .clicked()
                            {
                                actions.push(UiAction::SendRecentToWriting(crate::file_import::history_copy(entry, text)));
                            }
                            if home_row_action_btn(ui, p, "Copy", true, &copy_a11y)
                                .on_hover_text("Copy dictation to clipboard")
                                .clicked()
                            {
                                actions.push(UiAction::CopyText(crate::file_import::history_copy(entry, text), "Copied"));
                            }
                        });
                    });
                } else {
                    let a11y_snip = clip_text(text, 36);
                    let write_a11y = format!("To Writing: {a11y_snip}");
                    let copy_a11y = format!("Copy: {a11y_snip}");
                    let can_write = !view.transform_run.running;
                    let actions_reserve = if view.settings.dictation_only { 58.0 } else { 138.0 };
                    ui.horizontal(|ui| {
                        let left_w = (ui.available_width() - actions_reserve - 6.0).max(80.0);
                        ui.allocate_ui_with_layout(
                            vec2(left_w, 0.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_max_width(left_w);
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if !entry.app_name.trim().is_empty() {
                                    widgets::app_icon(ui, p, &entry.app_name, app_icon, 20.0);
                                } else if entry.kind == "file_import" {
                                    render_recent_source_badge_icon(ui, p, widgets::Icon::AudioFile);
                                } else {
                                    render_recent_source_badge_icon(ui, p, widgets::Icon::Mic);
                                }
                                render_recent_meta_line(ui, p, entry, time);
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if !view.settings.dictation_only
                                && home_row_action_btn(ui, p, "To Writing", can_write, &write_a11y)
                                    .on_hover_text("Edit a copy in Rewrite. Your previous draft stays in Kept.")
                                    .on_disabled_hover_text("Wait for the current Rewrite edit to finish.")
                                    .clicked()
                            {
                                actions.push(UiAction::SendRecentToWriting(crate::file_import::history_copy(entry, text)));
                            }
                            if home_row_action_btn(ui, p, "Copy", true, &copy_a11y)
                                .on_hover_text("Copy dictation to clipboard")
                                .clicked()
                            {
                                actions.push(UiAction::CopyText(crate::file_import::history_copy(entry, text), "Copied"));
                            }
                        });
                    });
                    widgets::delivery_hint(ui, p, &entry.outcome);
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&clipped)
                                .size(13.5)
                                .line_height(Some(19.0))
                                .color(p.fg),
                        )
                        .wrap(),
                    );
                }
            })
            .response;
        let hovered = ui.rect_contains_pointer(row_resp.rect);
        if hovered {
            let hover_fill = blend(p.bg, p.accent, if p.dark { 0.06 } else { 0.04 });
            ui.painter().set(
                bg_idx,
                Shape::rect_filled(row_resp.rect, CornerRadius::same(8), hover_fill),
            );
        }
    }
}

pub(crate) fn is_paste_ready_assessment(assess: Option<&LabAssessmentView>) -> bool {
    let Some(a) = assess else {
        return false;
    };
    if a.ceiling_reason.is_some() {
        return false;
    }
    if a.ready_as_written {
        return true;
    }
    let Some(score) = a.score else {
        return false;
    };
    let min_crit = a
        .criteria
        .iter()
        .map(|(_, v)| (*v).clamp(0.0, 5.0))
        .fold(5.0_f32, f32::min);
    let has_blocking_tier = a
        .gap_tiers
        .iter()
        .any(|t| matches!(t.as_str(), "critical" | "meaningful"));
    score >= 8.5 && min_crit >= 3.5 && !has_blocking_tier
}

pub(crate) fn has_actionable_refine_input(state: &LabUiState) -> bool {
    !state.selected_gaps.is_empty()
        || !state.custom_annotations.is_empty()
        || !state.annotation_draft.trim().is_empty()
        || state
            .floating_annotation
            .as_ref()
            .is_some_and(|f| !f.note.trim().is_empty())
}

pub(crate) fn collect_lab_engineer_action(state: &LabUiState) -> UiAction {
    let selected_gaps = state
        .assessment
        .as_ref()
        .map(|a| {
            a.gaps
                .iter()
                .enumerate()
                .filter(|(idx, _)| state.selected_gaps.contains(idx))
                .map(|(_, gap)| gap.clone())
                .collect()
        })
        .unwrap_or_default();
    let mut notes = state.custom_annotations.clone();
    let draft_note = state.annotation_draft.trim();
    if !draft_note.is_empty() {
        notes.push(draft_note.to_owned());
    }
    if let Some(floating) = &state.floating_annotation {
        let formatted = format_selection_annotation(&floating.quote, &floating.note);
        if !formatted.is_empty() {
            notes.push(formatted);
        }
    }
    UiAction::LabEngineer {
        selected_gaps,
        note: notes.join("\n"),
    }
}

pub fn use_pinned_lab_footer(layout: crate::theme::LayoutId, content_w: f32) -> bool {
    layout == crate::theme::LayoutId::Compact || content_w < 640.0
}

pub fn compact_footer_min_height(state: &LabUiState, view: &UiView<'_>) -> f32 {
    let has_active_callout = !state.busy_label.is_empty()
        || state.last_undo.is_some()
        || state.error.as_deref().is_some_and(|e| !e.trim().is_empty())
        || !state.status_note.trim().is_empty()
        || !view.retained.is_empty();
    if has_active_callout {
        112.0
    } else {
        56.0
    }
}

pub fn render_lab_with_footer_mode(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    pinned_footer: bool,
    actions: &mut Vec<UiAction>,
) {
    render_clipboard_recovery_banner(ui, p, view, actions);
    if view.retained.is_empty() {
        state.show_recovery = false;
    }

    let busy = !state.busy_label.is_empty();
    let has_draft = !state.draft.trim().is_empty();
    let has_fresh_grade =
        state.assessment.as_ref().and_then(|a| a.score).is_some() && !state.assessment_stale;
    let is_paste_ready = has_fresh_grade && is_paste_ready_assessment(state.assessment.as_ref());
    let has_actionable_input = has_actionable_refine_input(state);
    let fold_id = egui::Id::new(LAB_BOTTOM_CTA_BELOW_FOLD_ID);
    let top_cta = if pinned_footer {
        ui.ctx().data_mut(|d| d.insert_temp(fold_id, false));
        None
    } else if ui.ctx().data(|d| d.get_temp::<bool>(fold_id)).unwrap_or(false) {
        Some(TopDraftCta {
            has_draft,
            has_fresh_grade,
            is_paste_ready,
            has_actionable_input,
        })
    } else {
        None
    };

    // Wide Desk combines Project/Toolbox strip (left) and Models + New draft (right) on one compact row
    // when no project folder is attached; otherwise render two dedicated rows.
    let combined_top_row = ui.available_width() >= 720.0 && state.project_folder.is_none();
    if combined_top_row {
        render_lab_combined_utility_row(ui, p, view, state, busy, actions);
    } else {
        render_lab_header(ui, p, view, state, busy, actions);
    }

    // Inline Models popover card when opened
    if state.show_models_popover {
        ui.add_space(8.0);
        render_models_popover(ui, p, view, state, busy, actions);
    }

    if !combined_top_row {
        ui.add_space(6.0);
        render_lab_project_strip(ui, p, view, state, busy, actions);
    }
    if state.show_project_popover {
        ui.add_space(6.0);
        render_lab_project_popover(ui, p, view, state, busy, actions);
    }

    // Option B split Draft card (readiness pill on border, editor left + inline annotations margin right)
    ui.add_space(8.0);
    render_draft_card_with_tour(
        ui,
        p,
        state,
        busy,
        view.demo_score_tooltip,
        top_cta,
        Some(view.tour_registry),
        actions,
    );

    if pinned_footer {
        // On Compact / narrow / stacked Sidebar viewports, the primary CTA row and active status callouts live in
        // `TopBottomPanel::bottom` so `[Copy] [Refine] [···]` never scroll below the fold or clip half-off,
        // while open drawers render in an anchored bottom sheet right above the footer bar.
        ui.add_space(4.0);
        let prev_floating_custom_len = state.custom_annotations.len();
        // Render floating annotation box at the end so Compact CTA already ran first.
        render_floating_annotation_box(ui, p, view, state, busy, pinned_footer);
        if state.custom_annotations.len() != prev_floating_custom_len {
            actions.push(UiAction::LabPreviewInputsChanged);
        }
        return;
    }

    // Inline Desk CTA row + drawers + status bar:
    ui.add_space(10.0);
    let cta_rect = render_lab_cta_row(
        ui,
        p,
        state,
        has_draft,
        busy,
        has_fresh_grade,
        is_paste_ready,
        has_actionable_input,
        Some(view.tour_registry),
        actions,
    );
    let now_below_fold = cta_rect.top() >= ui.clip_rect().bottom() - 2.0;
    let prev_below_fold = ui.ctx().data(|d| d.get_temp::<bool>(fold_id)).unwrap_or(false);
    if now_below_fold != prev_below_fold {
        ui.ctx().data_mut(|d| d.insert_temp(fold_id, now_below_fold));
        ui.ctx().request_repaint();
    }

    render_lab_drawers(ui, p, view, state, has_draft, busy, true, actions);

    // Semantic pass outcome callout / active progress + Cancel / recovery bar
    render_lab_status_bars(
        ui,
        p,
        view,
        state,
        busy,
        has_fresh_grade,
        is_paste_ready,
        true,
        actions,
    );

    let prev_floating_custom_len = state.custom_annotations.len();
    // Render after CTA row so clicking Refine/Engineer directly on Desk reads the note before outside-click closes it.
    render_floating_annotation_box(ui, p, view, state, busy, pinned_footer);
    if state.custom_annotations.len() != prev_floating_custom_len {
        actions.push(UiAction::LabPreviewInputsChanged);
    }
}

pub fn render_lab_compact_footer(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    actions: &mut Vec<UiAction>,
) {
    if view.retained.is_empty() {
        state.show_recovery = false;
    }
    let busy = !state.busy_label.is_empty();
    let has_draft = !state.draft.trim().is_empty();
    let has_fresh_grade =
        state.assessment.as_ref().and_then(|a| a.score).is_some() && !state.assessment_stale;
    let is_paste_ready = has_fresh_grade && is_paste_ready_assessment(state.assessment.as_ref());
    let has_actionable_input = has_actionable_refine_input(state);

    let has_open_drawer = state.show_more_menu
        || state.save_fav_open
        || state.show_library
        || (state.show_archived && !state.archived.is_empty())
        || (state.show_recovery && !view.retained.is_empty());

    let sheet_id = egui::Id::new("lab_compact_bottom_sheet");
    let open_frame_key = sheet_id.with("open_frame");
    let mut sheet_rect_opt: Option<Rect> = None;
    let footer_rect = ui.max_rect();
    if has_open_drawer {
        let pass_nr = ui.ctx().cumulative_pass_nr();
        if ui.ctx().data(|d| d.get_temp::<u64>(open_frame_key)).is_none() {
            ui.ctx().data_mut(|d| d.insert_temp(open_frame_key, pass_nr));
        }
        let measured_bottom_h = ui
            .ctx()
            .data(|d| d.get_temp::<f32>(egui::Id::new("lab_compact_bottom_total_h")))
            .unwrap_or_else(|| compact_dock_height(view) + compact_footer_min_height(state, view));
        let total_bottom_h = measured_bottom_h.max(compact_dock_height(view) + compact_footer_min_height(state, view));
        let screen = ui.ctx().screen_rect();
        let sheet_w = footer_rect.width().clamp(240.0, 460.0);
        let est_h = ui
            .ctx()
            .data(|d| d.get_temp::<f32>(sheet_id.with("last_h")))
            .unwrap_or(190.0);
        let x = footer_rect.left() + (footer_rect.width() - sheet_w) * 0.5;
        let min_y = screen.top() + 58.0;
        let max_bottom = (screen.bottom() - total_bottom_h - 6.0).max(min_y + 110.0);
        let max_y = (max_bottom - 90.0).max(min_y);
        let y = (max_bottom - est_h).clamp(min_y, max_y);
        let max_scroll_h = ((max_bottom - min_y) - 22.0).clamp(90.0, 260.0);
        let area_resp = egui::Area::new(sheet_id)
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(x, y))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                let inner = Frame::default()
                    .fill(p.bg)
                    .stroke(Stroke::new(1.0_f32, blend(p.line, p.accent, 0.35)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(10, 10))
                    .show(ui, |ui| {
                        ui.set_width(sheet_w);
                        ui.set_max_width(sheet_w);
                        ScrollArea::vertical()
                            .id_salt("lab_compact_sheet_scroll")
                            .max_height(max_scroll_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                render_lab_drawers(
                                    ui, p, view, state, has_draft, busy, false, actions,
                                );
                            });
                    });
                ui.ctx()
                    .data_mut(|d| d.insert_temp(sheet_id.with("last_h"), inner.response.rect.height()));
            });
        sheet_rect_opt = Some(area_resp.response.rect);
    } else {
        ui.ctx().data_mut(|d| d.remove::<u64>(open_frame_key));
    }

    let has_active_callout = busy
        || state.last_undo.is_some()
        || state.error.as_deref().is_some_and(|e| !e.trim().is_empty())
        || !state.status_note.trim().is_empty()
        || !view.retained.is_empty();
    if has_active_callout {
        render_lab_status_bars(
            ui,
            p,
            view,
            state,
            busy,
            has_fresh_grade,
            is_paste_ready,
            false,
            actions,
        );
        ui.add_space(6.0);
    }

    let _ = render_lab_cta_row(
        ui,
        p,
        state,
        has_draft,
        busy,
        has_fresh_grade,
        is_paste_ready,
        has_actionable_input,
        Some(view.tour_registry),
        actions,
    );

    if let Some(sheet_rect) = sheet_rect_opt {
        let opened_frame = ui
            .ctx()
            .data(|d| d.get_temp::<u64>(open_frame_key))
            .unwrap_or(0);
        let still_open = state.show_more_menu
            || state.save_fav_open
            || state.show_library
            || (state.show_archived && !state.archived.is_empty())
            || (state.show_recovery && !view.retained.is_empty());
        if still_open
            && ui.ctx().cumulative_pass_nr() > opened_frame.saturating_add(1)
            && !ui.ctx().memory(|m| m.any_popup_open())
            && ui.ctx().input(|i| {
                i.pointer.primary_clicked()
                    && i.pointer.interact_pos().is_some_and(|pos| {
                        !sheet_rect.contains(pos) && !footer_rect.contains(pos)
                    })
            })
        {
            state.show_more_menu = false;
            state.save_fav_open = false;
            state.show_library = false;
            state.show_archived = false;
            state.show_recovery = false;
        }
    }

    let measured_bottom_h =
        (ui.ctx().screen_rect().bottom() - (ui.min_rect().top() - 10.0)).max(0.0);
    let bottom_key = egui::Id::new("lab_compact_bottom_total_h");
    let prev_bottom_h = ui.ctx().data(|d| d.get_temp::<f32>(bottom_key));
    ui.ctx().data_mut(|d| d.insert_temp(bottom_key, measured_bottom_h));
    if prev_bottom_h.is_none_or(|prev| (prev - measured_bottom_h).abs() > 1.0) {
        ui.ctx().request_repaint();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_lab_cta_row(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    has_draft: bool,
    busy: bool,
    has_fresh_grade: bool,
    is_paste_ready: bool,
    has_actionable_input: bool,
    tour_registry: Option<&TourRegistry>,
    actions: &mut Vec<UiAction>,
) -> Rect {
    // Primary action row:
    // - Before scoring (or edited/stale): [ Engineer ]  ...  [ ··· ]
    // - Once scored:
    //   - Needs detail / Keep refining with actionable items: [ Copy ] [ Refine (primary) ] ... [ ··· ]
    //   - Paste ready or 0 items selected: [ Copy (primary) ] [ Refine ] ... [ ··· ]
    let mut cta_btn_rect: Option<Rect> = None;
    let row_resp = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if has_fresh_grade {
            let refine_is_primary = !is_paste_ready && has_actionable_input;
            let copy_enabled = has_draft && !busy;
            let refine_enabled = has_draft && !busy && has_actionable_input;

            let copy_resp = if refine_is_primary {
                widgets::secondary_btn(ui, p, "Copy", copy_enabled)
            } else {
                widgets::primary_btn(ui, p, "Copy", copy_enabled)
            };
            if copy_resp.on_hover_text("Copy prompt to clipboard").clicked() {
                actions.push(UiAction::CopyText(state.draft.clone(), "Copied draft"));
            }

            let refine_resp = if refine_is_primary {
                widgets::primary_btn(ui, p, "Refine", refine_enabled)
            } else {
                widgets::secondary_btn(ui, p, "Refine", refine_enabled)
            };
            let refine_resp = refine_resp
                .on_hover_text("Ctrl+Enter · Refine draft using checked annotations and notes")
                .on_disabled_hover_text(if !has_actionable_input {
                    "Check an annotation or add a note to refine"
                } else {
                    "Refine draft using checked annotations and notes"
                });
            cta_btn_rect = Some(refine_resp.rect);
            if let Some(reg) = tour_registry {
                reg.track("lab.engineer", &refine_resp);
            }
            if refine_resp.clicked() {
                actions.push(collect_lab_engineer_action(state));
            }
        } else {
            let eng_enabled = has_draft && !busy;
            let eng_resp = widgets::primary_btn(ui, p, "Refine", eng_enabled)
                .on_hover_text("Ctrl+Enter · Refine clarity while preserving intent and scope")
                .on_disabled_hover_text(if busy {
                    "Wait for the active pass to finish"
                } else {
                    "Write or dictate a draft first"
                });
            cta_btn_rect = Some(eng_resp.rect);
            if let Some(reg) = tour_registry {
                reg.track("lab.engineer", &eng_resp);
            }
            if eng_resp.clicked() {
                actions.push(collect_lab_engineer_action(state));
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (more_rect, mut more_resp) =
                ui.allocate_exact_size(vec2(38.0, 32.0), Sense::click());
            more_resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "More draft actions")
            });
            let hovered = more_resp.hovered();
            let more_fill = if state.show_more_menu {
                blend(p.surface, p.accent, 0.16)
            } else if hovered {
                p.surface2
            } else {
                Color32::TRANSPARENT
            };
            let more_stroke = if state.show_more_menu {
                Stroke::new(1.0_f32, p.accent.gamma_multiply(0.75))
            } else {
                Stroke::new(1.0_f32, p.line)
            };
            ui.painter()
                .rect(more_rect, CornerRadius::same(8), more_fill, more_stroke, StrokeKind::Inside);
            widgets::draw_icon(
                ui.painter(),
                Rect::from_center_size(more_rect.center(), vec2(15.0, 15.0)),
                widgets::Icon::More,
                if state.show_more_menu || hovered { p.fg } else { p.muted },
            );
            if more_resp.has_focus() {
                ui.painter().rect_stroke(
                    more_rect.expand(2.0),
                    CornerRadius::same(9),
                    Stroke::new(2.0_f32, p.accent),
                    StrokeKind::Outside,
                );
            }
            more_resp = more_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("More draft actions");
            if let Some(reg) = tour_registry {
                reg.track("lab.more", &more_resp);
            }
            if more_resp.clicked() {
                state.show_more_menu = !state.show_more_menu;
            }
        });
    });
    cta_btn_rect.unwrap_or(row_resp.response.rect)
}

fn render_compact_top_cta_btn(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    cta: TopDraftCta,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let (label, enabled, is_primary, hover_text, disabled_hover) = if cta.has_fresh_grade {
        (
            "Refine",
            cta.has_draft && !busy && cta.has_actionable_input,
            !cta.is_paste_ready && cta.has_actionable_input,
            "Ctrl+Enter · Refine draft using checked annotations and notes",
            if !cta.has_actionable_input {
                "Check an annotation or add a note to refine"
            } else {
                "Refine draft using checked annotations and notes"
            },
        )
    } else {
        (
            "Refine",
            cta.has_draft && !busy,
            true,
            "Ctrl+Enter · Refine clarity while preserving intent and scope",
            "Write a draft to refine",
        )
    };
    let (fg, fill, stroke) = if !enabled {
        (
            p.disabled_btn_fg(),
            p.disabled_btn_fill(),
            Stroke::new(1.0_f32, p.line_soft()),
        )
    } else if is_primary {
        (p.accent_fg, p.accent, Stroke::NONE)
    } else {
        (p.fg, p.surface, Stroke::new(1.0_f32, p.line))
    };
    let mut rich = RichText::new(label).size(11.5).color(fg);
    if is_primary {
        rich = rich.strong();
    }
    let btn = egui::Button::new(rich)
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(6))
        .min_size(vec2(0.0, 22.0));
    let mut resp = if enabled {
        ui.add(btn)
    } else {
        widgets::add_disabled_btn(ui, btn)
    };
    if resp.has_focus() {
        ui.painter().rect_stroke(
            resp.rect.expand(1.5),
            CornerRadius::same(7),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let resp = resp
        .on_hover_text(hover_text)
        .on_disabled_hover_text(disabled_hover);
    if resp.clicked() {
        actions.push(collect_lab_engineer_action(state));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_lab_drawers(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    has_draft: bool,
    busy: bool,
    leading_space: bool,
    actions: &mut Vec<UiAction>,
) {
    let mut first = !leading_space;
    let mut gap = |ui: &mut Ui, px: f32| {
        if first {
            first = false;
        } else {
            ui.add_space(px);
        }
    };
    if state.show_more_menu {
        gap(ui, 8.0);
        render_more_actions_bar(ui, p, view, state, has_draft, busy, actions);
    }
    if state.save_fav_open {
        gap(ui, 10.0);
        render_save_favorite_prompt(ui, p, state, has_draft, actions);
    }
    if state.show_library {
        gap(ui, 10.0);
        render_favorites_panel(ui, p, view, state, actions);
    }
    if state.show_archived && !state.archived.is_empty() {
        gap(ui, 10.0);
        render_archived_panel(ui, p, state, busy, actions);
    }
    if state.show_recovery && !view.retained.is_empty() {
        gap(ui, 10.0);
        render_lab_recovery_panel(ui, p, view, state, actions);
    }
}

fn resolved_local_stage_summary(
    view: &UiView<'_>,
    chosen_local: &str,
) -> (String, bool, bool) {
    let pinned = chosen_local.trim();
    if !pinned.is_empty() {
        return (pinned.to_owned(), false, !view.ollama_available);
    }
    if let Some(entry) = crate::local_llm::selected_builtin_model_entry(
        view.settings,
        view.installed_local_llm_ids,
    )
    .filter(|_| view.local_llm_status.runtime_installed)
    {
        return (format!("Built-in · {}", entry.name), true, false);
    }
    if view.settings.local_ai_backend == crate::storage::LocalAiBackend::BuiltIn {
        return (
            crate::cleanup::builtin_local_prompt_label(view.settings).to_owned(),
            true,
            false,
        );
    }
    (
        view.settings.local_model.clone(),
        false,
        !view.ollama_available,
    )
}

fn render_lab_header_controls_rtl(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let (local_summary, _, _) =
        resolved_local_stage_summary(view, &view.settings.engine_local_model);
    let writing =
        provider_model_summary(view.settings.prompt_engine, &local_summary, view.settings);
    let runtime_tag = if view.settings.prompt_engine == PromptProvider::Local {
        "On-device"
    } else {
        "Cloud"
    };
    let models_btn_label = format!("Models · {writing} · {runtime_tag}");
    let can_new_draft = !busy
        && (!state.draft.trim().is_empty()
            || !state.custom_annotations.is_empty()
            || !state.annotation_draft.trim().is_empty()
            || state.project_folder.is_some()
            || state.assessment.is_some());

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        crate::ui::feature_options::render_feature_options_trigger(
            ui,
            p,
            view,
            crate::ui::FeatureWindow::PromptLab,
            false,
            actions,
        );
        if widgets::secondary_btn(ui, p, "New draft", can_new_draft)
            .on_disabled_hover_text(if busy {
                "Wait for the active pass to finish"
            } else {
                "Already on an empty draft"
            })
            .clicked()
        {
            state.show_more_menu = false;
            state.show_models_popover = false;
            state.show_project_popover = false;
            state.score_breakdown_pinned = false;
            state.show_recovery = false;
            actions.push(UiAction::LabNewDraft);
        }
        let toggle = models_dropdown_btn(ui, p, &models_btn_label, state.show_models_popover);
        view.tour_registry.track("lab.models", &toggle);
        if toggle
            .on_hover_text(format!(
                "{models_btn_label}\nClick to change Prompt Lab target and models"
            ))
            .clicked()
        {
            state.show_models_popover = !state.show_models_popover;
            if state.show_models_popover {
                state.show_project_popover = false;
            }
        }
    });
}

fn render_lab_combined_utility_row(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        render_lab_project_add_and_toolbox(ui, p, state, actions, None, Some(view.tour_registry));
        render_lab_header_controls_rtl(ui, p, view, state, busy, actions);
    });
}

fn render_lab_header(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal(|ui| {
        render_lab_header_controls_rtl(ui, p, view, state, busy, actions);
    });
}

fn models_dropdown_btn(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    expanded: bool,
) -> egui::Response {
    let font_id = FontId::proportional(13.0);
    let base_col = if expanded { p.fg } else { p.muted };
    let pad_l = 12.0_f32;
    let gap_chev = 7.0_f32;
    let chev_w = 8.0_f32;
    let pad_r = 10.0_f32;
    let max_btn_w = (ui.available_width() - 4.0).max(120.0);
    let max_text_w = (max_btn_w - pad_l - gap_chev - chev_w - pad_r).max(40.0);
    let probe_galley =
        widgets::layout_clipped_legend(ui.painter(), label, font_id.clone(), base_col, max_text_w);
    let btn_w = (pad_l + probe_galley.size().x + gap_chev + chev_w + pad_r).min(max_btn_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(btn_w, 32.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let hovered = resp.hovered();
    let fill = if expanded {
        p.surface2
    } else if hovered {
        blend(p.surface, p.accent, if p.dark { 0.08 } else { 0.05 })
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if expanded {
        Stroke::new(1.0_f32, blend(p.line, p.accent, 0.45))
    } else if hovered {
        Stroke::new(1.0_f32, p.line_soft())
    } else {
        Stroke::NONE
    };
    ui.painter()
        .rect(rect, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);
    let draw_col = if expanded || hovered { p.fg } else { p.muted };
    let galley = if draw_col == base_col {
        probe_galley
    } else {
        ui.painter()
            .layout_no_wrap(probe_galley.text().to_owned(), font_id, draw_col)
    };
    let text_pos = pos2(
        rect.left() + pad_l,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, draw_col);
    let chev_center = pos2(rect.right() - pad_r - chev_w * 0.5, rect.center().y);
    paint_card_chevron(ui.painter(), chev_center, expanded, draw_col);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(9),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn render_target_segmented_control(
    ui: &mut Ui,
    p: &Palette,
    current: PromptTarget,
    enabled: bool,
) -> Option<PromptTarget> {
    let mut picked = None;
    let avail_w = ui.available_width().max(132.0);
    let seg_w = ((avail_w - 10.0) / 3.0).clamp(44.0, 70.0);
    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (tgt, lbl) in [
                    (PromptTarget::Auto, "Auto"),
                    (PromptTarget::ClaudeCode, "Coding"),
                    (PromptTarget::General, "General"),
                ] {
                    let selected = current == tgt;
                    let (rect, mut resp) = ui.allocate_exact_size(vec2(seg_w, 28.0), Sense::click());
                    if !enabled {
                        resp.flags
                            .remove(egui::response::Flags::ENABLED | egui::response::Flags::HOVERED);
                    }
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::RadioButton,
                            enabled,
                            selected,
                            lbl,
                        )
                    });
                    let hovered = enabled && resp.hovered();
                    let (fill, stroke, text_col) = if !enabled {
                        if selected {
                            (
                                p.disabled_btn_fill(),
                                Stroke::new(1.0_f32, p.line_soft()),
                                p.disabled_btn_fg(),
                            )
                        } else {
                            (Color32::TRANSPARENT, Stroke::NONE, p.disabled_btn_fg())
                        }
                    } else if selected {
                        (p.accent, Stroke::NONE, p.accent_fg)
                    } else if hovered {
                        (p.surface2, Stroke::NONE, p.fg)
                    } else {
                        (Color32::TRANSPARENT, Stroke::NONE, p.muted)
                    };
                    let painter = ui.painter();
                    painter.rect_filled(rect, CornerRadius::same(6), fill);
                    if stroke != Stroke::NONE {
                        painter.rect_stroke(rect, CornerRadius::same(6), stroke, StrokeKind::Inside);
                    }
                    let font = if selected {
                        FontId::new(12.5, FontFamily::Name("semibold".into()))
                    } else {
                        FontId::proportional(12.5)
                    };
                    let gal = widgets::layout_clipped_legend(
                        painter,
                        lbl,
                        font,
                        text_col,
                        (seg_w - 10.0).max(24.0),
                    );
                    painter.galley(
                        pos2(rect.center().x - gal.size().x * 0.5, rect.center().y - gal.size().y * 0.5),
                        gal,
                        text_col,
                    );
                    if resp.has_focus() {
                        let focus_col = if selected { p.fg } else { p.accent };
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(6),
                            Stroke::new(2.0_f32, focus_col),
                            StrokeKind::Inside,
                        );
                    }
                    if enabled {
                        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                    let resp = resp.on_hover_text(tgt.label());
                    if enabled && resp.clicked() && !selected {
                        picked = Some(tgt);
                    }
                }
            });
        });
    picked
}

fn target_caption(target: PromptTarget) -> &'static str {
    match target {
        PromptTarget::Auto => "Detects coding vs. general from your draft",
        PromptTarget::ClaudeCode => "Tailored for coding agents and technical specs",
        PromptTarget::General => "Structured for general writing and analysis",
    }
}

#[allow(clippy::too_many_arguments)]
fn render_model_role_block(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    role_title: &str,
    provider: PromptProvider,
    local_model: &str,
    col_w: f32,
    is_writing: bool,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let warn = crate::ui::provider_warning(
        provider,
        view.settings.cloud_enabled,
        view.api_keys_present,
    );
    let (display_local, using_builtin, raw_ollama_offline) =
        resolved_local_stage_summary(view, local_model);
    let ollama_offline = provider == PromptProvider::Local && !using_builtin && raw_ollama_offline;
    let builtin_ready = view.local_llm_status.runtime_installed
        && crate::local_llm::selected_builtin_model_entry(
            view.settings,
            view.installed_local_llm_ids,
        )
        .is_some();
    let builtin_missing = provider == PromptProvider::Local && using_builtin && !builtin_ready;
    ui.horizontal_wrapped(|ui| {
        ui.set_min_height(20.0);
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        let heading_col = if busy { p.muted } else { p.fg };
        ui.label(RichText::new(role_title).size(12.0).strong().color(heading_col));
        let location = if provider == PromptProvider::Local { "On this device" } else { "Cloud" };
        ui.label(RichText::new(location).size(12.0).color(p.muted));
        if provider == PromptProvider::Local && using_builtin {
            widgets::badge(ui, p, "Built-in", Some(p.accent));
        }
        if let Some((warn_txt, is_missing_key)) = warn {
            widgets::badge(
                ui,
                p,
                warn_txt,
                Some(if is_missing_key { p.rec } else { p.amber }),
            );
        }
        if builtin_missing {
            widgets::badge(ui, p, "Check Settings", Some(p.amber));
        }
        if ollama_offline {
            widgets::badge(ui, p, "Ollama offline", Some(p.amber));
        }
    });

    ui.add_space(4.0);
    let prov_w = 112.0_f32.min((col_w * 0.42).max(96.0));
    let model_w = (col_w - prov_w - 8.0).clamp(110.0, 240.0);
    let prov_id = if is_writing {
        "lab_pop_writing_provider"
    } else {
        "lab_pop_checking_provider"
    };
    let local_id = if is_writing {
        "lab_pop_writing_model"
    } else {
        "lab_pop_checking_model"
    };
    let cloud_id = if is_writing {
        "lab_pop_writing_cloud_model"
    } else {
        "lab_pop_checking_cloud_model"
    };

    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let prov_lbl = provider.label();
            widgets::bounded_combo(
                ui,
                prov_id,
                prov_lbl,
                Some(prov_lbl),
                prov_w,
                |ui| {
                    for prov in PromptProvider::ALL {
                        if ui
                            .selectable_label(provider == prov, prov.label())
                            .clicked()
                            && provider != prov
                        {
                            actions.push(if is_writing {
                                UiAction::SetPromptEngine(prov)
                            } else {
                                UiAction::SetPromptJudge(prov)
                            });
                        }
                    }
                },
            );

            if provider == PromptProvider::Local {
                let effective_ollama = if local_model.trim().is_empty() {
                    view.settings.local_model.as_str()
                } else {
                    local_model
                };
                if !view.models.is_empty() {
                    let selected_lbl = if using_builtin {
                        display_local.as_str()
                    } else {
                        effective_ollama
                    };
                    widgets::bounded_combo(
                        ui,
                        local_id,
                        selected_lbl,
                        Some(selected_lbl),
                        model_w,
                        |ui| {
                            if view.settings.local_ai_backend != crate::storage::LocalAiBackend::Ollama {
                                let auto_lbl = if using_builtin {
                                    display_local.as_str()
                                } else {
                                    "Built-in (auto)"
                                };
                                if ui
                                    .selectable_label(local_model.trim().is_empty() && using_builtin, auto_lbl)
                                    .clicked()
                                    && !local_model.trim().is_empty()
                                {
                                    actions.push(if is_writing {
                                        UiAction::SetEngineLocalModel(String::new())
                                    } else {
                                        UiAction::SetJudgeLocalModel(String::new())
                                    });
                                }
                            }
                            for m in view.models {
                                let selected = !using_builtin && effective_ollama == m;
                                if ui.selectable_label(selected, m).clicked() && !selected {
                                    actions.push(if is_writing {
                                        UiAction::SetEngineLocalModel(m.clone())
                                    } else {
                                        UiAction::SetJudgeLocalModel(m.clone())
                                    });
                                }
                            }
                        },
                    );
                } else if !display_local.trim().is_empty() {
                    ui.allocate_ui_with_layout(
                        vec2(model_w, 26.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_max_width(model_w);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&display_local).size(12.0).color(p.muted),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&display_local);
                        },
                    );
                }
            } else {
                render_lab_cloud_model_combo(
                    ui,
                    cloud_id,
                    provider,
                    view.settings,
                    model_w,
                    actions,
                );
            }
        });
    });
}

fn render_models_popover(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let engine_local = view.settings.engine_local_model.as_str();
    let judge_local = view.settings.judge_local_model.as_str();

    widgets::frame_titled(ui, p, "Active models", None, false, |ui| {
        let avail_w = ui.available_width().max(220.0);
        let wide_header = avail_w >= 510.0;
        let two_col_models = avail_w >= 580.0;

        let click_more = |ui: &mut Ui, state: &mut LabUiState, actions: &mut Vec<UiAction>| {
            if widgets::secondary_btn(ui, p, "Prompt Lab Options...", true)
                .on_hover_text("Open paid cloud toggle, API keys, and @file Vibe Coding settings")
                .clicked()
            {
                state.show_models_popover = false;
                actions.push(UiAction::OpenFeatureOptions {
                    window: crate::ui::FeatureWindow::PromptLab,
                    home_tab: None,
                    highlight: Some("lab.cloud"),
                });
            }
        };
        let click_close = |ui: &mut Ui, state: &mut LabUiState| {
            if widgets::ghost_btn(ui, p, "Close", true)
                .on_hover_text("Close (Esc)")
                .clicked()
            {
                state.show_models_popover = false;
            }
        };

        let target_label_col = if busy { p.muted } else { p.fg };
        let render_target_group = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
            ui.label(RichText::new("Target").size(12.5).strong().color(target_label_col));
            if let Some(next_tgt) =
                render_target_segmented_control(ui, p, view.settings.prompt_target, !busy)
            {
                actions.push(UiAction::SetPromptTarget(next_tgt));
            }
        };

        // Band 1: Target segmented control (+ header actions on wide layouts)
        if avail_w >= 300.0 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                render_target_group(ui, actions);
                if wide_header {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        click_close(ui, state);
                        click_more(ui, state, actions);
                    });
                }
            });
        } else {
            ui.label(RichText::new("Target").size(12.5).strong().color(target_label_col));
            ui.add_space(4.0);
            if let Some(next_tgt) =
                render_target_segmented_control(ui, p, view.settings.prompt_target, !busy)
            {
                actions.push(UiAction::SetPromptTarget(next_tgt));
            }
        }

        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(target_caption(view.settings.prompt_target))
                    .size(11.5)
                    .color(p.muted),
            )
            .wrap(),
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        // Band 2: Writing & Checking selectors
        if two_col_models {
            let gap = 16.0_f32;
            let col_w = ((avail_w - gap) * 0.5).max(240.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    vec2(col_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(col_w);
                        ui.set_max_width(col_w);
                        render_model_role_block(
                            ui,
                            p,
                            view,
                            "Writing",
                            view.settings.prompt_engine,
                            engine_local,
                            col_w,
                            true,
                            busy,
                            actions,
                        );
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(col_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(col_w);
                        ui.set_max_width(col_w);
                        render_model_role_block(
                            ui,
                            p,
                            view,
                            "Checking",
                            view.settings.prompt_judge,
                            judge_local,
                            col_w,
                            false,
                            busy,
                            actions,
                        );
                    },
                );
            });
        } else {
            render_model_role_block(
                ui,
                p,
                view,
                "Writing",
                view.settings.prompt_engine,
                engine_local,
                avail_w,
                true,
                busy,
                actions,
            );
            ui.add_space(10.0);
            render_model_role_block(
                ui,
                p,
                view,
                "Checking",
                view.settings.prompt_judge,
                judge_local,
                avail_w,
                false,
                busy,
                actions,
            );
        }

        // Band 3: Compact footer actions when header is narrow
        if !wide_header {
            ui.add_space(10.0);
            widgets::hline_soft(ui, p);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                click_more(ui, state, actions);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    click_close(ui, state);
                });
            });
        }
    });
}

fn folder_display_name(path: &str) -> &str {
    std::path::Path::new(path.trim())
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("project")
}

fn project_pill_button(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    attached: bool,
    expanded: bool,
) -> egui::Response {
    let font_id = FontId::proportional(12.5);
    let pad_l = 9.0_f32;
    let icon_sz = 14.0_f32;
    let gap_icon = 6.0_f32;
    let gap_chev = if attached { 6.0_f32 } else { 0.0 };
    let chev_w = if attached { 8.0_f32 } else { 0.0 };
    let pad_r = 10.0_f32;
    let max_btn_w = (ui.available_width() - 36.0).max(140.0);
    let max_text_w = (max_btn_w - pad_l - icon_sz - gap_icon - gap_chev - chev_w - pad_r).max(40.0);
    let base_col = if attached || expanded { p.fg } else { p.muted };
    let probe_galley =
        widgets::layout_clipped_legend(ui.painter(), label, font_id.clone(), base_col, max_text_w);
    let btn_w = (pad_l + icon_sz + gap_icon + probe_galley.size().x + gap_chev + chev_w + pad_r)
        .min(max_btn_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(btn_w, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let hovered = resp.hovered();
    let fill = if expanded {
        blend(p.surface2, p.accent, if p.dark { 0.16 } else { 0.10 })
    } else if attached {
        blend(p.surface, p.accent, if p.dark { 0.11 } else { 0.07 })
    } else if hovered {
        p.surface2
    } else {
        p.surface
    };
    let stroke = if expanded || attached {
        Stroke::new(1.0_f32, blend(p.line, p.accent, 0.50))
    } else if hovered {
        Stroke::new(1.0_f32, p.line)
    } else {
        Stroke::new(1.0_f32, p.line_soft())
    };
    ui.painter()
        .rect(rect, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);

    let icon_rect = Rect::from_center_size(
        pos2(rect.left() + pad_l + icon_sz * 0.5, rect.center().y),
        vec2(icon_sz, icon_sz),
    );
    let icon_col = if attached || expanded { p.accent } else { p.muted };
    widgets::draw_icon(ui.painter(), icon_rect, widgets::Icon::Folder, icon_col);

    let draw_col = if attached || expanded || hovered {
        p.fg
    } else {
        p.muted
    };
    let galley = if draw_col == base_col {
        probe_galley
    } else {
        ui.painter()
            .layout_no_wrap(probe_galley.text().to_owned(), font_id, draw_col)
    };
    let text_x = rect.left() + pad_l + icon_sz + gap_icon;
    ui.painter().galley(
        pos2(text_x, rect.center().y - galley.size().y * 0.5),
        galley,
        draw_col,
    );

    if attached {
        let chev_center = pos2(rect.right() - pad_r - chev_w * 0.5, rect.center().y);
        paint_card_chevron(ui.painter(), chev_center, expanded, draw_col);
    }

    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(9),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn render_lab_toolbox_badges(
    ui: &mut Ui,
    p: &Palette,
    state: &LabUiState,
    actions: &mut Vec<UiAction>,
) {
    if let Some(tb_summary) = state
        .toolbox_summary
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        let tb_label = format!("Toolbox: {tb_summary}");
        let tb_resp = widgets::clickable_badge(ui, p, &tb_label, Some(p.accent)).on_hover_text(
            "Always-on tools & commands file included alongside any project folder. Click to configure in Settings → Integrations.",
        );
        if tb_resp.clicked() {
            actions.push(UiAction::GoSettingsSection(SettingsSection::Integrations));
        }
    }
    if let Some(tb_err) = state
        .toolbox_error
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        let err_resp = widgets::clickable_badge(ui, p, "Toolbox error", Some(p.amber))
            .on_hover_text(format!("{tb_err}\nClick to fix in Settings → Integrations."));
        if err_resp.clicked() {
            actions.push(UiAction::GoSettingsSection(SettingsSection::Integrations));
        }
    }
}

fn render_lab_project_add_and_toolbox(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    actions: &mut Vec<UiAction>,
    hint: Option<&str>,
    tour_registry: Option<&TourRegistry>,
) {
    let pill_resp = project_pill_button(
        ui,
        p,
        "Add project folder",
        false,
        state.show_project_popover,
    )
    .on_hover_text(
        "Point Prompt Lab at a local project folder for file paths, stack, and commands",
    );
    if let Some(reg) = tour_registry {
        reg.track("lab.project", &pill_resp);
    }
    if pill_resp.clicked() {
        state.show_project_popover = !state.show_project_popover;
        if state.show_project_popover {
            state.show_models_popover = false;
            ui.ctx()
                .memory_mut(|m| m.request_focus(egui::Id::new(LAB_PROJECT_PATH_ID)));
            actions.push(UiAction::LabPreviewInputsChanged);
        }
    }
    if !state.show_project_popover {
        if let Some(hint_text) = hint {
            ui.add(egui::Label::new(RichText::new(hint_text).size(12.0).color(p.faint)).wrap());
        }
    }
    render_lab_toolbox_badges(ui, p, state, actions);
}

fn render_lab_project_strip(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let wide = ui.available_width() >= 540.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        if let Some(folder_path) = state.project_folder.clone() {
            let name = state
                .project_preview
                .as_ref()
                .map(|pr| pr.project_name.as_str())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| folder_display_name(&folder_path));
            let pill_label = format!("Project: {name}");
            let pill_resp = project_pill_button(ui, p, &pill_label, true, state.show_project_popover)
                .on_hover_text(format!(
                    "{folder_path}\nClick to inspect, switch, or preview project context"
                ));
            view.tour_registry.track("lab.project", &pill_resp);
            if pill_resp.clicked() {
                state.show_project_popover = !state.show_project_popover;
                if state.show_project_popover {
                    state.show_models_popover = false;
                    ui.ctx()
                        .memory_mut(|m| m.request_focus(egui::Id::new(LAB_PROJECT_PATH_ID)));
                    actions.push(UiAction::LabPreviewInputsChanged);
                }
            }

            if !busy {
                let (x_rect, x_resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                x_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        "Detach project folder",
                    )
                });
                if x_resp.hovered() {
                    ui.painter()
                        .rect_filled(x_rect, CornerRadius::same(6), p.surface2);
                }
                if x_resp.has_focus() {
                    ui.painter().rect_stroke(
                        x_rect.expand(2.0),
                        CornerRadius::same(6),
                        Stroke::new(2.0_f32, p.accent),
                        StrokeKind::Outside,
                    );
                }
                widgets::draw_close_x(
                    ui.painter(),
                    x_rect,
                    if x_resp.hovered() { p.fg } else { p.muted },
                );
                if x_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Detach project folder from this draft")
                    .clicked()
                {
                    state.show_project_popover = false;
                    actions.push(UiAction::LabSetProjectFolder(None));
                }
            }

            if state.project_scanning {
                ui.add(egui::Spinner::new().size(12.0).color(p.accent));
                ui.label(RichText::new("Scanning folder…").size(12.0).color(p.muted));
            } else if let Some(ref err) = state.project_error {
                ui.add(egui::Label::new(RichText::new(err).size(12.0).color(p.rec)).wrap());
            } else if let Some(ref preview) = state.project_preview {
                let mut meta_parts = Vec::new();
                if !preview.stack_tags.is_empty() {
                    let top_stack: Vec<&str> =
                        preview.stack_tags.iter().map(String::as_str).take(2).collect();
                    meta_parts.push(top_stack.join(", "));
                }
                meta_parts.push(format!("{} files", preview.files_count));
                if !preview.matched_files.is_empty() {
                    meta_parts.push(format!("{} matched", preview.matched_files.len()));
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(meta_parts.join(" · "))
                            .size(12.0)
                            .color(p.muted),
                    )
                    .wrap(),
                );
            }
            render_lab_toolbox_badges(ui, p, state, actions);
        } else {
            let hint = wide.then_some(
                if !view.settings.lab_recent_folders.is_empty()
                    || !view.settings.vibe_coding_roots.is_empty()
                {
                    "Ground prompts in a repo's files, stack, and commands (or pick a recent folder)"
                } else {
                    "Ground prompts in a repo's files, stack, and commands"
                },
            );
            render_lab_project_add_and_toolbox(
                ui,
                p,
                state,
                actions,
                hint,
                Some(view.tour_registry),
            );
        }
    });
}

/// Up to five folders you could switch to: not the one in use, not listed twice and not in `skip`.
fn other_folders(from: &[String], in_use: Option<&str>, skip: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in from.iter().map(|path| path.trim()).filter(|path| !path.is_empty()) {
        let same = |other: &str| other.trim().eq_ignore_ascii_case(path);
        if out.len() < 5 && !in_use.is_some_and(same) && !skip.iter().any(|o| same(o)) && !out.iter().any(|o| same(o)) {
            out.push(path.to_owned());
        }
    }
    out
}

/// Which files of the project go along with this prompt.
fn project_match_line(preview: &crate::project_context::ProjectContextPreview) -> String {
    if preview.preview_body.trim().is_empty() && preview.files_count > 0 {
        "Draft fills the local context window; project context will be omitted (shorten draft or switch to cloud)".to_owned()
    } else if !preview.matched_files.is_empty() {
        format!("Matched for this draft: {}", preview.matched_files.join(", "))
    } else if preview.files_count > 0 {
        format!("Using project overview & layout ({} files indexed)", preview.files_count)
    } else {
        "Empty folder (no non-secret files indexed)".to_owned()
    }
}

fn render_lab_project_popover(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let attached_path = state.project_folder.clone();
    let badge_text = state
        .project_preview
        .as_ref()
        .map(|pr| format!("{} files", pr.files_count));
    widgets::frame_titled(
        ui,
        p,
        "Project context",
        badge_text.as_deref(),
        false,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                let browse_lbl = if attached_path.is_some() {
                    "Change folder…"
                } else {
                    "Browse folder…"
                };
                if widgets::primary_btn(ui, p, browse_lbl, !busy).clicked() {
                    actions.push(UiAction::LabBrowseProjectFolder);
                }
                if attached_path.is_some() {
                    if widgets::secondary_btn(
                        ui,
                        p,
                        "Refresh",
                        !busy && !state.project_scanning,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::LabRefreshProjectFolder);
                    }
                    if widgets::ghost_btn(ui, p, "Detach", !busy).clicked() {
                        state.show_project_popover = false;
                        actions.push(UiAction::LabSetProjectFolder(None));
                    }
                }
                if widgets::ghost_btn(ui, p, "Close", true)
                    .on_hover_text("Close (Esc)")
                    .clicked()
                {
                    state.show_project_popover = false;
                }
            });

            ui.add_space(8.0);
            let avail_w = ui.available_width().max(180.0);
            let input_w = (avail_w - 86.0).max(110.0);
            let mut submit_path = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let edit_resp = ui.add_enabled(
                    !busy,
                    TextEdit::singleline(&mut state.project_path_input)
                        .id(egui::Id::new(LAB_PROJECT_PATH_ID))
                        .hint_text(
                            RichText::new(r"Paste folder path (e.g. C:\dev\my-project)")
                                .color(p.muted),
                        )
                        .desired_width(input_w),
                );
                if edit_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit_path = true;
                }
                let can_attach = !busy && !state.project_path_input.trim().is_empty();
                if widgets::secondary_btn(ui, p, "Attach", can_attach).clicked() {
                    submit_path = true;
                }
            });
            if submit_path && !state.project_path_input.trim().is_empty() {
                actions.push(UiAction::LabSetProjectFolder(Some(
                    state.project_path_input.clone(),
                )));
            }

            if let Some(ref err) = state.project_error {
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new(err).size(12.0).color(p.rec)).wrap());
            }

            // Separate Recent folders (clearable) and Workspace folders (managed in Settings)
            let recent_folders =
                other_folders(&view.settings.lab_recent_folders, attached_path.as_deref(), &[]);
            if !view.settings.lab_recent_folders.is_empty() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Recent folders").size(11.5).color(p.muted));
                    ui.add_space(6.0);
                    if widgets::ghost_btn(ui, p, "Clear recent", !busy)
                        .on_hover_text(
                            "Clear recent Prompt Lab folders (workspace roots are managed in Settings)",
                        )
                        .clicked()
                    {
                        actions.push(UiAction::LabClearRecentFolders);
                    }
                });
                if !recent_folders.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for path in &recent_folders {
                            let lbl = folder_display_name(path);
                            if widgets::secondary_btn(ui, p, lbl, !busy)
                                .on_hover_text(path)
                                .clicked()
                            {
                                actions.push(UiAction::LabSetProjectFolder(Some(path.clone())));
                            }
                        }
                    });
                }
            }

            let workspace_folders = other_folders(
                &view.settings.vibe_coding_roots,
                attached_path.as_deref(),
                &view.settings.lab_recent_folders,
            );
            if !workspace_folders.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Workspace folders")
                        .size(11.5)
                        .color(p.muted),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for path in &workspace_folders {
                        let lbl = folder_display_name(path);
                        if widgets::secondary_btn(ui, p, lbl, !busy)
                            .on_hover_text(path)
                            .clicked()
                        {
                            actions.push(UiAction::LabSetProjectFolder(Some(path.clone())));
                        }
                    }
                });
            }

            if attached_path.is_some() {
                ui.add_space(8.0);
                widgets::hline_soft(ui, p);
                ui.add_space(8.0);
                if state.project_scanning {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(13.0).color(p.accent));
                        ui.label(
                            RichText::new("Scanning project files, stack, and symbols…")
                                .size(12.0)
                                .color(p.muted),
                        );
                    });
                } else if let Some(ref preview) = state.project_preview {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "Sent to {} · .env/key files skipped; common secret patterns redacted (best effort)",
                                preview.budget_label
                            ))
                            .size(12.0)
                            .color(p.muted),
                        )
                        .wrap(),
                    );
                    if !preview.stack_tags.is_empty() {
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("Stack: {}", preview.stack_tags.join(", ")))
                                    .size(12.0)
                                    .color(p.fg),
                            )
                            .wrap(),
                        );
                    }
                    if !preview.commands.is_empty() {
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "Commands: {}",
                                    preview.commands.join(" | ")
                                ))
                                .size(12.0)
                                .color(p.muted),
                            )
                            .wrap(),
                        );
                    }
                    ui.add_space(4.0);
                    let empty_for_budget =
                        preview.preview_body.trim().is_empty() && preview.files_count > 0;
                    let matched_line = project_match_line(preview);
                    let matched_color = if empty_for_budget {
                        p.muted
                    } else {
                        Palette::ensure_text_aa(p.accent, p.surface, p.fg)
                    };
                    ui.add(
                        egui::Label::new(RichText::new(matched_line).size(12.0).color(matched_color))
                            .wrap(),
                    );

                    if !preview.preview_body.trim().is_empty() {
                        ui.add_space(6.0);
                        let toggle_lbl = if state.show_project_context_preview {
                            "Hide context preview"
                        } else {
                            "Preview sent context"
                        };
                        if widgets::ghost_btn(ui, p, toggle_lbl, true).clicked() {
                            actions.push(UiAction::LabToggleProjectContextPreview);
                        }
                        if state.show_project_context_preview {
                            ui.add_space(4.0);
                            Frame::default()
                                .fill(p.surface2)
                                .stroke(Stroke::new(1.0_f32, p.line_soft()))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ScrollArea::vertical()
                                        .id_salt("lab_project_ctx_preview_scroll")
                                        .max_height(150.0)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&preview.preview_body)
                                                        .size(11.5)
                                                        .color(p.fg),
                                                )
                                                .wrap()
                                                .selectable(true),
                                            );
                                        });
                                });
                        }
                    }
                }
            } else {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Tip: drag & drop any project folder onto Prompt Lab. Files stay local until you run Refine or Check.",
                        )
                        .size(11.5)
                        .color(p.muted),
                    )
                    .wrap(),
                );
            }
        },
    );
}

fn render_more_actions_bar(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    has_draft: bool,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let lib_label = if view.favorites.is_empty() {
        "Library".to_owned()
    } else {
        format!("Library ({})", view.favorites.len())
    };
    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                if widgets::secondary_btn(ui, p, "Rewrite from scratch", has_draft && !busy)
                    .clicked()
                {
                    state.show_more_menu = false;
                    actions.push(UiAction::LabRewriteScratch);
                }
                if widgets::secondary_btn(ui, p, "Paste", has_draft && !busy)
                    .on_hover_text("Ctrl+Shift+Enter · pastes into the window you came from")
                    .clicked()
                {
                    state.show_more_menu = false;
                    actions.push(UiAction::LabPasteDraft);
                }
                if widgets::secondary_btn(ui, p, "Save favorite", has_draft).clicked() {
                    state.show_more_menu = false;
                    let opening = !state.save_fav_open;
                    state.save_fav_open = opening;
                    if opening {
                        state.show_library = false;
                        state.show_archived = false;
                        state.show_recovery = false;
                        ui.ctx()
                            .memory_mut(|m| m.request_focus(egui::Id::new(LAB_SAVE_FAV_NAME_ID)));
                    }
                }
                if widgets::secondary_btn(ui, p, &lib_label, true).clicked() {
                    state.show_more_menu = false;
                    let opening = !state.show_library;
                    state.show_library = opening;
                    if opening {
                        state.save_fav_open = false;
                        state.show_archived = false;
                        state.show_recovery = false;
                    }
                }
                if !state.archived.is_empty() {
                    let arch_label = format!("Archived ({})", state.archived.len());
                    if widgets::secondary_btn(ui, p, &arch_label, true).clicked() {
                        state.show_more_menu = false;
                        let opening = !state.show_archived;
                        state.show_archived = opening;
                        if opening {
                            state.save_fav_open = false;
                            state.show_library = false;
                            state.show_recovery = false;
                        }
                    }
                }
                if !view.retained.is_empty() {
                    let rec_label = format!("Recovery ({})", view.retained.len());
                    if widgets::secondary_btn(ui, p, &rec_label, true).clicked() {
                        state.show_more_menu = false;
                        let opening = !state.show_recovery;
                        state.show_recovery = opening;
                        if opening {
                            state.save_fav_open = false;
                            state.show_library = false;
                            state.show_archived = false;
                        }
                    }
                }
            });
        });
}

fn render_favorites_panel(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    actions: &mut Vec<UiAction>,
) {
    let count_badge = format!("{} saved", view.favorites.len());
    widgets::frame_titled(ui, p, "Library", Some(&count_badge), false, |ui| {
        let mut clear_undo = false;
        if let Some((_, ref removed)) = state.last_removed_favorite {
            let msg = format!("Removed “{}”", removed.name);
            widgets::tinted_action_banner(
                ui,
                p,
                p.amber,
                CornerRadius::same(8),
                Margin::symmetric(10, 7),
                &msg,
                false,
                true,
                |ui, rtl| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if rtl {
                        if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                            clear_undo = true;
                        }
                        if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                            actions.push(UiAction::LabUndoDeleteFavorite);
                        }
                    } else {
                        if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                            actions.push(UiAction::LabUndoDeleteFavorite);
                        }
                        if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                            clear_undo = true;
                        }
                    }
                },
            );
            ui.add_space(8.0);
        }
        if clear_undo {
            state.last_removed_favorite = None;
        }

        if view.favorites.is_empty() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(
                        "No saved favorites yet. Use Save favorite below your draft to store reusable prompts.",
                    )
                    .size(13.0)
                    .color(p.muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                        state.show_library = false;
                    }
                });
            });
            return;
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Reusable prompts saved on this machine")
                    .size(12.0)
                    .color(p.muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                    state.show_library = false;
                }
            });
        });
        ui.add_space(6.0);
        widgets::hline(ui, p);
        ui.add_space(6.0);

        ScrollArea::vertical()
            .id_salt("lab_favorites_scroll")
            .max_height(240.0)
            .show(ui, |ui| {
                for (idx, fav) in view.favorites.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(6.0);
                        widgets::hline(ui, p);
                        ui.add_space(6.0);
                    }
                    let render_fav_meta = |ui: &mut Ui| {
                        ui.label(RichText::new(&fav.name).size(14.0).strong().color(p.fg));
                        if fav.uses > 0 {
                            widgets::badge(ui, p, &format!("{} uses", fav.uses), None);
                        }
                        if !fav.when.is_empty() {
                            ui.label(RichText::new(&fav.when).size(11.5).color(p.faint));
                        }
                    };
                    let mut render_fav_actions = |ui: &mut Ui, rtl: bool| {
                        let order = if rtl { [2usize, 1, 0] } else { [0usize, 1, 2] };
                        for slot in order {
                            match slot {
                                0 => {
                                    if widgets::secondary_btn(ui, p, "Load", true).clicked() {
                                        actions.push(UiAction::LabLoadFavorite(idx));
                                        state.show_library = false;
                                    }
                                }
                                1 => {
                                    if widgets::secondary_btn(ui, p, "Copy", true).clicked() {
                                        actions.push(UiAction::CopyText(
                                            fav.text.clone(),
                                            "Copied favorite",
                                        ));
                                    }
                                }
                                _ => {
                                    if widgets::danger_btn(ui, p, "Delete", true).clicked() {
                                        actions.push(UiAction::LabDeleteFavorite(idx));
                                    }
                                }
                            }
                        }
                    };
                    if ui.available_width() >= 420.0 {
                        ui.horizontal(|ui| {
                            render_fav_meta(ui);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                render_fav_actions(ui, true);
                            });
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            render_fav_meta(ui);
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            render_fav_actions(ui, false);
                        });
                    }
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(clip_text(&fav.text, 160))
                            .size(12.5)
                            .color(p.muted),
                    );
                }
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_draft_card_with_tour(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    busy: bool,
    force_tooltip_open: bool,
    top_cta: Option<TopDraftCta>,
    tour_registry: Option<&TourRegistry>,
    actions: &mut Vec<UiAction>,
) {
    let (readiness_label, readiness_tint) =
        readiness_badge(p, state.assessment.as_ref(), state.assessment_stale);
    let draft_id = egui::Id::new(LAB_DRAFT_ID);
    let focused = ui.ctx().memory(|m| m.has_focus(draft_id));
    let has_draft = !state.draft.trim().is_empty();
    let has_diff = state
        .prev_draft
        .as_deref()
        .is_some_and(|prev| prev != state.draft);
    if !has_diff {
        state.show_diff = false;
    }

    let avail_w = ui.available_width();
    let split_side_by_side = avail_w >= 640.0;
    let mut score_resp_opt: Option<Response> = None;

    if split_side_by_side {
        let gap = 12.0_f32;
        let margin_w = (avail_w * 0.37).clamp(235.0, 325.0);
        let left_w = (avail_w - margin_w - gap).max(280.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Left deck: double-bezel machined housing for Draft editor
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                widgets::machined_bezel_frame(
                    ui,
                    p,
                    focused,
                    false,
                    Margin::symmetric(14, 12),
                    |ui| {
                        score_resp_opt = Some(render_draft_deck_body(
                            ui,
                            p,
                            state,
                            draft_id,
                            12,
                            busy,
                            has_diff,
                            &readiness_label,
                            readiness_tint,
                            top_cta,
                            tour_registry,
                            actions,
                        ));
                    },
                );
            });

            // Right deck: elevated matte card for Annotations
            ui.allocate_ui_with_layout(vec2(margin_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(margin_w);
                widgets::elevated_card(ui, p, false, Margin::symmetric(12, 12), |ui| {
                    let inner_w = ui.available_width().max(160.0);
                    render_annotations_margin(
                        ui, p, state, has_draft, busy, inner_w, actions,
                    );
                });
            });
        });
    } else {
        let has_items = state.assessment.as_ref().is_some_and(|a| !a.gaps.is_empty())
            || !state.custom_annotations.is_empty();
        let compact_h = ui.ctx().screen_rect().height() <= 820.0;
        let stacked_rows = if compact_h && has_items {
            5
        } else if compact_h {
            6
        } else {
            8
        };

        widgets::machined_bezel_frame(ui, p, focused, false, Margin::symmetric(12, 10), |ui| {
            score_resp_opt = Some(render_draft_deck_body(
                ui,
                p,
                state,
                draft_id,
                stacked_rows,
                busy,
                has_diff,
                &readiness_label,
                readiness_tint,
                top_cta,
                tour_registry,
                actions,
            ));
        });
        ui.add_space(10.0);
        widgets::elevated_card(ui, p, false, Margin::symmetric(12, 10), |ui| {
            let inner_w = ui.available_width().max(160.0);
            render_annotations_margin(ui, p, state, has_draft, busy, inner_w, actions);
        });
    }

    if let Some(score_resp) = score_resp_opt {
        let toggled_this_frame = score_resp.clicked();
        if toggled_this_frame {
            state.score_breakdown_pinned = !state.score_breakdown_pinned;
        }
        let assess_ref = state.assessment.as_ref();
        let stale = state.assessment_stale;
        show_instant_score_tooltip(
            ui,
            &score_resp,
            p,
            assess_ref,
            stale,
            &mut state.score_breakdown_pinned,
            toggled_this_frame,
            force_tooltip_open,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_draft_deck_body(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    draft_id: egui::Id,
    editor_rows: usize,
    busy: bool,
    has_diff: bool,
    readiness_label: &str,
    readiness_tint: Option<Color32>,
    top_cta: Option<TopDraftCta>,
    tour_registry: Option<&TourRegistry>,
    actions: &mut Vec<UiAction>,
) -> Response {
    let mut score_resp_out: Option<Response> = None;
    let inner_w = ui.available_width();
    let narrow_header = inner_w < 520.0;
    let versions_on_row2 =
        narrow_header || (top_cta.is_some() && state.revisions.len() > 1 && inner_w < 610.0);
    let has_version_controls =
        state.revisions.len() > 1 || has_diff || !state.version_label.trim().is_empty();

    let render_version_controls = |ui: &mut Ui, state: &mut LabUiState, actions: &mut Vec<UiAction>| {
        if state.revisions.len() > 1 {
            let selected_label = state
                .revisions
                .iter()
                .find(|(idx, _)| *idx == state.current_rev)
                .map(|(_, lbl)| lbl.as_str())
                .or_else(|| {
                    if state.version_label.is_empty() {
                        None
                    } else {
                        Some(state.version_label.as_str())
                    }
                })
                .unwrap_or("Current draft");

            ui.add_enabled_ui(!busy, |ui| {
                let combo_w = if narrow_header { 150.0_f32 } else { 160.0_f32 };
                widgets::bounded_combo(
                    ui,
                    "lab_revisions_combo",
                    selected_label,
                    Some(selected_label),
                    combo_w,
                    |ui| {
                        for (rev_idx, rev_label) in &state.revisions {
                            let is_cur = state.current_rev == *rev_idx;
                            if ui.selectable_label(is_cur, rev_label).clicked() && !is_cur {
                                actions.push(UiAction::LabSelectRevision(*rev_idx));
                            }
                        }
                    },
                );
            });
        } else if !state.version_label.trim().is_empty() {
            ui.label(
                RichText::new(&state.version_label)
                    .size(12.0)
                    .color(p.faint),
            );
        }
        if has_diff {
            let diff_fill = if state.show_diff {
                blend(p.surface, p.accent, 0.16)
            } else {
                Color32::TRANSPARENT
            };
            let diff_stroke = if state.show_diff {
                Stroke::new(1.0_f32, p.accent.gamma_multiply(0.65))
            } else {
                Stroke::new(1.0_f32, p.line_soft())
            };
            let diff_btn = egui::Button::new(
                RichText::new("Changes")
                    .size(11.5)
                    .color(if state.show_diff { p.fg } else { p.muted }),
            )
            .fill(diff_fill)
            .stroke(diff_stroke)
            .corner_radius(CornerRadius::same(6))
            .min_size(vec2(0.0, 22.0));
            let diff_resp = ui
                .add(diff_btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Compare current revision against previous revision");
            if diff_resp.has_focus() {
                ui.painter().rect_stroke(
                    diff_resp.rect.expand(2.0),
                    CornerRadius::same(6),
                    Stroke::new(2.0_f32, p.accent),
                    StrokeKind::Outside,
                );
            }
            if diff_resp.clicked() {
                state.show_diff = !state.show_diff;
            }
        }
    };

    let mut top_cta_rendered = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            RichText::new("Draft")
                .font(FontId::new(15.5, FontFamily::Name("humanist".into())))
                .color(p.fg),
        );
        let badge_resp = widgets::hoverable_badge(ui, p, readiness_label, readiness_tint);
        let hit = badge_resp
            .interact(egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        hit.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, readiness_label)
        });
        if hit.has_focus() {
            ui.painter().rect_stroke(
                hit.rect.expand(2.5),
                CornerRadius::same(99),
                Stroke::new(2.0_f32, p.accent),
                StrokeKind::Outside,
            );
        }
        score_resp_out = Some(hit);

        let words = state.draft.split_whitespace().count();
        let saved_text = if state.saved_note.trim().is_empty() {
            "Saved locally"
        } else {
            state.saved_note.as_str()
        };
        if !(words == 0 && saved_text == "Saved locally") {
            let saved_color = if saved_text == "Saved locally" {
                p.green
            } else {
                p.muted
            };
            ui.label(RichText::new(saved_text).size(12.0).color(saved_color));
        }

        ui.label(RichText::new(format!("{words} words")).size(12.0).color(p.faint));

        if !versions_on_row2 {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(cta) = top_cta {
                    render_compact_top_cta_btn(ui, p, state, cta, busy, actions);
                    top_cta_rendered = true;
                }
                render_version_controls(ui, state, actions);
            });
        } else if let Some(cta) = top_cta.filter(|_| ui.available_width() >= 76.0) {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                render_compact_top_cta_btn(ui, p, state, cta, busy, actions);
                top_cta_rendered = true;
            });
        }
    });

    if versions_on_row2 && (has_version_controls || (top_cta.is_some() && !top_cta_rendered)) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if has_version_controls {
                render_version_controls(ui, state, actions);
            }
            if let Some(cta) = top_cta.filter(|_| !top_cta_rendered) {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    render_compact_top_cta_btn(ui, p, state, cta, busy, actions);
                });
            }
        });
    }

    if state.show_diff {
        if let Some(prev) = state.prev_draft.as_deref() {
            ui.add_space(6.0);
            render_revision_diff_box(ui, p, prev, &state.draft);
        }
    }

    ui.add_space(8.0);
    render_lab_draft_editor(
        ui,
        p,
        state,
        draft_id,
        BoxStyle {
            size: 0.0,
            line: None,
            rows: editor_rows,
            margin: Margin::same(12),
            frame: true,
            hint: "Write a prompt or describe what you want it to do.".into(),
        },
        busy,
        tour_registry,
        actions,
    );
    if !state.draft.trim().is_empty() {
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Tip: select or right-click drag text in your draft to pin an inline note.",
                )
                .size(11.5)
                .color(p.faint),
            )
            .wrap(),
        );
    } else if !busy {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            ui.label(
                RichText::new("Start from a draft or try an example:")
                    .size(11.5)
                    .color(p.muted),
            );
            if widgets::secondary_btn(ui, p, "Try a sample prompt", true).clicked() {
                state.draft = LAB_SAMPLE_PROMPT.to_owned();
                actions.push(UiAction::LabDraftChanged(state.draft.clone()));
                ui.ctx()
                    .memory_mut(|m| m.request_focus(egui::Id::new(LAB_DRAFT_ID)));
            }
        });
    }

    score_resp_out.expect("badge response created")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DiffLine {
    Removed(String),
    Added(String),
}

fn compute_line_diff_with_omitted(prev: &str, curr: &str) -> (Vec<DiffLine>, usize) {
    let a: Vec<&str> = prev.lines().take(200).collect();
    let b: Vec<&str> = curr.lines().take(200).collect();
    let m = a.len();
    let n = b.len();
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if a[i] == b[j] {
                1 + dp[i + 1][j + 1]
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if a[i] == b[j] {
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            if !a[i].trim().is_empty() {
                out.push(DiffLine::Removed(a[i].to_owned()));
            }
            i += 1;
        } else {
            if !b[j].trim().is_empty() {
                out.push(DiffLine::Added(b[j].to_owned()));
            }
            j += 1;
        }
    }
    while i < m {
        if !a[i].trim().is_empty() {
            out.push(DiffLine::Removed(a[i].to_owned()));
        }
        i += 1;
    }
    while j < n {
        if !b[j].trim().is_empty() {
            out.push(DiffLine::Added(b[j].to_owned()));
        }
        j += 1;
    }
    let omitted = out.len().saturating_sub(40);
    out.truncate(40);
    (out, omitted)
}

#[cfg(test)]
pub(crate) fn compute_line_diff(prev: &str, curr: &str) -> Vec<DiffLine> {
    compute_line_diff_with_omitted(prev, curr).0
}

fn render_revision_diff_box(ui: &mut Ui, p: &Palette, prev: &str, curr: &str) {
    let (diff, omitted) = compute_line_diff_with_omitted(prev, curr);
    Frame::default()
        .fill(p.surface2)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt("lab_diff_scroll")
                .max_height(130.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if diff.is_empty() {
                        ui.label(
                            RichText::new("Line order or whitespace updated")
                                .size(12.0)
                                .color(p.muted),
                        );
                    } else {
                        for line in &diff {
                            let (prefix, text, raw_col) = match line {
                                DiffLine::Removed(s) => ("- ", s.as_str(), p.rec),
                                DiffLine::Added(s) => ("+ ", s.as_str(), p.green),
                            };
                            let col = Palette::ensure_text_aa(raw_col, p.surface2, p.fg);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{prefix}{text}"))
                                        .size(12.0)
                                        .color(col),
                                )
                                .wrap(),
                            );
                        }
                        if omitted > 0 {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!("+{omitted} more lines not shown"))
                                    .size(11.5)
                                    .color(p.muted),
                            );
                        }
                    }
                });
        });
}

pub(crate) fn extract_char_slice(text: &str, start_char: usize, end_char: usize) -> String {
    let (lo, hi) = if start_char <= end_char {
        (start_char, end_char)
    } else {
        (end_char, start_char)
    };
    text.chars().skip(lo).take(hi.saturating_sub(lo)).collect()
}

pub(crate) fn sanitize_annotation_quote(raw: &str) -> String {
    let single_line = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('"', "'");
    let count = single_line.chars().count();
    if count <= 180 {
        single_line
    } else {
        let mut clipped: String = single_line.chars().take(179).collect();
        clipped.push('…');
        clipped
    }
}

pub(crate) fn format_selection_annotation(quote: &str, note: &str) -> String {
    let clean_note = note.trim();
    if clean_note.is_empty() {
        return String::new();
    }
    let clean_quote = sanitize_annotation_quote(quote);
    if clean_quote.is_empty() {
        clean_note.to_owned()
    } else {
        format!("On \"{clean_quote}\": {clean_note}")
    }
}

pub(crate) fn clamp_floating_box_pos(
    anchor: Pos2,
    box_size: Vec2,
    screen: Rect,
    bottom_inset: f32,
) -> Pos2 {
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - box_size.x - 8.0).max(min_x);
    let min_y = screen.top() + 60.0;
    let max_y = (screen.bottom() - bottom_inset - box_size.y - 8.0).max(min_y);
    pos2(anchor.x.clamp(min_x, max_x), anchor.y.clamp(min_y, max_y))
}

fn paint_draft_selection_highlight(
    painter: &egui::Painter,
    galley: &egui::Galley,
    galley_pos: Pos2,
    clip_rect: Rect,
    lo: usize,
    hi: usize,
    fill: Color32,
) {
    if lo >= hi || galley.rows.is_empty() {
        return;
    }
    let start_c = galley.from_ccursor(egui::text::CCursor::new(lo));
    let end_c = galley.from_ccursor(egui::text::CCursor::new(hi));
    let start_row = start_c.rcursor.row.min(galley.rows.len() - 1);
    let end_row = end_c.rcursor.row.min(galley.rows.len() - 1);
    let start_rect = galley.pos_from_cursor(&start_c);
    let end_rect = galley.pos_from_cursor(&end_c);
    let row_painter = painter.with_clip_rect(clip_rect);
    for row_idx in start_row..=end_row {
        let placed = &galley.rows[row_idx];
        let row_rect = placed.rect;
        let left_local = if row_idx == start_row {
            start_rect.left()
        } else {
            row_rect.left()
        };
        let right_local = if row_idx == end_row {
            end_rect.right().max(end_rect.left())
        } else {
            row_rect.right().max(row_rect.left() + 6.0)
        };
        if right_local > left_local {
            let highlight = Rect::from_min_max(
                pos2(galley_pos.x + left_local, galley_pos.y + row_rect.top()),
                pos2(galley_pos.x + right_local, galley_pos.y + row_rect.bottom()),
            );
            row_painter.rect_filled(highlight, CornerRadius::same(2), fill);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_lab_draft_editor(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    draft_id: egui::Id,
    style: BoxStyle,
    busy: bool,
    tour_registry: Option<&TourRegistry>,
    actions: &mut Vec<UiAction>,
) {
    let mut hint = RichText::new(&style.hint).color(p.muted);
    let mut layouter = |ui: &Ui, text: &str, width: f32| style.layout(ui, text, width, p.fg);
    let mut editor = TextEdit::multiline(&mut state.draft)
        .id(draft_id)
        .desired_rows(style.rows)
        .desired_width(f32::INFINITY)
        .margin(style.margin);
    if !style.frame {
        hint = hint.size(style.size);
        editor = editor.frame(false).font(FontId::proportional(style.size)).layouter(&mut layouter);
    }
    let output = editor.hint_text(hint).show(ui);
    // The redesigns' note button sits outside the box, so a highlight outlives the cursor there.
    let keep_highlight = !style.frame && !output.response.has_focus();
    if let Some(reg) = tour_registry {
        reg.track("lab.draft", &output.response);
        reg.track("lab.editor", &output.response);
    }

    let (secondary_pressed, secondary_down, secondary_released, pointer_pos) = ui.input(|i| {
        (
            i.pointer.secondary_pressed(),
            i.pointer.secondary_down(),
            i.pointer.secondary_released(),
            i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()),
        )
    });
    let secondary_held = secondary_down || secondary_pressed || secondary_released;
    let menu_open = output.response.context_menu_opened();
    let floating_box_rect = state.floating_annotation.as_ref().and_then(|_| {
        ui.ctx()
            .data(|d| d.get_temp::<Rect>(egui::Id::new("lab_floating_annotation_box_rect")))
    });

    // Right-click drag-to-highlight: press starts an anchor, dragging highlights live, release pops Annotate.
    let mut right_drag_opened_annotation = false;
    if !state.draft.is_empty() {
        if secondary_pressed {
            let over_floating = pointer_pos
                .zip(floating_box_rect)
                .is_some_and(|(p_pos, r)| r.contains(p_pos));
            if !over_floating && output.response.hovered() {
                if let Some(pos) = pointer_pos.filter(|p_pos| output.response.rect.contains(*p_pos)) {
                    let idx = output
                        .galley
                        .cursor_from_pos(pos - output.galley_pos)
                        .ccursor
                        .index;
                    state.right_drag_selection = Some((idx, idx, false));
                } else {
                    state.right_drag_selection = None;
                }
            } else {
                state.right_drag_selection = None;
            }
        } else if secondary_down {
            if let (Some((anchor, ref mut cur, ref mut did_drag)), Some(pos)) =
                (state.right_drag_selection, pointer_pos)
            {
                let idx = output
                    .galley
                    .cursor_from_pos(pos - output.galley_pos)
                    .ccursor
                    .index;
                *cur = idx;
                if idx != anchor {
                    *did_drag = true;
                }
                if *did_drag {
                    let (lo, hi) = if anchor <= idx {
                        (anchor, idx)
                    } else {
                        (idx, anchor)
                    };
                    let slice = extract_char_slice(&state.draft, lo, hi);
                    if !slice.trim().is_empty() {
                        state.draft_selection = Some((lo, hi, slice));
                    } else {
                        state.draft_selection = None;
                    }
                }
            }
        } else if secondary_released {
            if let Some((anchor, mut cur, mut did_drag)) = state.right_drag_selection.take() {
                if let Some(pos) = pointer_pos {
                    cur = output
                        .galley
                        .cursor_from_pos(pos - output.galley_pos)
                        .ccursor
                        .index;
                }
                if cur != anchor {
                    did_drag = true;
                }
                if anchor != cur {
                    let (lo, hi) = if anchor <= cur {
                        (anchor, cur)
                    } else {
                        (cur, anchor)
                    };
                    let slice = extract_char_slice(&state.draft, lo, hi);
                    if !slice.trim().is_empty() {
                        state.draft_selection = Some((lo, hi, slice.clone()));
                        if !busy {
                            let anchor_pos = pointer_pos.unwrap_or_else(|| {
                                let cur_cursor =
                                    output.galley.from_ccursor(egui::text::CCursor::new(hi));
                                let off = output.galley.pos_from_cursor(&cur_cursor).left_bottom();
                                pos2(output.galley_pos.x + off.x, output.galley_pos.y + off.y)
                            });
                            state.floating_annotation = Some(FloatingAnnotationState {
                                quote: sanitize_annotation_quote(&slice),
                                note: String::new(),
                                anchor_pos: [anchor_pos.x, anchor_pos.y],
                                opened_frame: ui.ctx().cumulative_pass_nr(),
                                needs_focus: true,
                            });
                            right_drag_opened_annotation = true;
                            ui.memory_mut(|m| m.close_popup());
                        }
                    } else {
                        state.draft_selection = None;
                    }
                } else if did_drag {
                    state.draft_selection = None;
                }
            }
        } else {
            state.right_drag_selection = None;
        }
    } else {
        state.right_drag_selection = None;
    }

    if let Some(range) = output.cursor_range {
        let [a, b] = range.sorted_cursors();
        if a.ccursor.index < b.ccursor.index && state.right_drag_selection.is_none() {
            let slice = extract_char_slice(&state.draft, a.ccursor.index, b.ccursor.index);
            if !slice.trim().is_empty() {
                state.draft_selection = Some((a.ccursor.index, b.ccursor.index, slice));
            } else if !menu_open
                && !secondary_held
                && state.right_drag_selection.is_none()
                && state.floating_annotation.is_none()
            {
                state.draft_selection = None;
            }
        } else if !menu_open
            && !secondary_held
            && state.right_drag_selection.is_none()
            && state.floating_annotation.is_none()
        {
            state.draft_selection = None;
        }
    } else if !keep_highlight
        && !menu_open
        && !secondary_held
        && state.right_drag_selection.is_none()
        && state.floating_annotation.is_none()
    {
        state.draft_selection = None;
    }

    // Draw accent highlight whenever our preserved selection is active and TextEdit isn't drawing its own range.
    let cursor_has_range = output
        .cursor_range
        .is_some_and(|r| r.primary.ccursor.index != r.secondary.ccursor.index);
    if let Some((lo, hi, _)) = state.draft_selection {
        if !cursor_has_range {
            let fill = p.accent.gamma_multiply(if p.dark { 0.30 } else { 0.24 });
            paint_draft_selection_highlight(
                ui.painter(),
                &output.galley,
                output.galley_pos,
                output.response.rect.shrink(4.0).intersect(ui.clip_rect()),
                lo,
                hi,
                fill,
            );
        }
    }

    if output.response.has_focus()
        && !busy
        && state.draft_selection.is_some()
        && ui.input_mut(|i| {
            i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::A)
                || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::A)
        })
    {
        if let Some((_, _, ref sel)) = state.draft_selection {
            let cursor_anchor = output
                .cursor_range
                .map(|r| output.galley.pos_from_cursor(&r.primary).left_bottom())
                .map_or_else(
                    || output.response.rect.center(),
                    |off| pos2(output.galley_pos.x + off.x, output.galley_pos.y + off.y),
                );
            state.floating_annotation = Some(FloatingAnnotationState {
                quote: sanitize_annotation_quote(sel),
                note: String::new(),
                anchor_pos: [cursor_anchor.x, cursor_anchor.y],
                opened_frame: ui.ctx().cumulative_pass_nr(),
                needs_focus: true,
            });
        }
    }

    if !right_drag_opened_annotation {
        output.response.context_menu(|ui| {
            let click_pos = ui
                .input(|i| i.pointer.interact_pos())
                .unwrap_or_else(|| output.response.rect.center());
            if let Some((_, _, ref sel)) = state.draft_selection {
                let annotate_btn = egui::Button::new("Annotate selection…");
                if ui.add_enabled(!busy, annotate_btn).clicked() {
                    state.floating_annotation = Some(FloatingAnnotationState {
                        quote: sanitize_annotation_quote(sel),
                        note: String::new(),
                        anchor_pos: [click_pos.x, click_pos.y],
                        opened_frame: ui.ctx().cumulative_pass_nr(),
                        needs_focus: true,
                    });
                    ui.close_menu();
                }
                if ui.button("Copy selection").clicked() {
                    actions.push(UiAction::CopyText(sel.clone(), "Copied selection"));
                    ui.close_menu();
                }
            } else {
                ui.add_enabled(
                    false,
                    egui::Button::new("Annotate selection… (highlight text first)"),
                );
                if !busy && ui.button("Add quick note…").clicked() {
                    state.floating_annotation = Some(FloatingAnnotationState {
                        quote: String::new(),
                        note: String::new(),
                        anchor_pos: [click_pos.x, click_pos.y],
                        opened_frame: ui.ctx().cumulative_pass_nr(),
                        needs_focus: true,
                    });
                    ui.close_menu();
                }
            }
        });
    }

    if output.response.changed() {
        state.draft_selection = None;
        state.right_drag_selection = None;
        actions.push(UiAction::LabDraftChanged(state.draft.clone()));
    }
    if output.response.lost_focus() {
        actions.push(UiAction::LabDraftBlurred);
    }
}

fn compact_dock_height(view: &UiView<'_>) -> f32 {
    if view.settings.layout == crate::theme::LayoutId::Compact {
        56.0
    } else {
        0.0
    }
}

fn render_floating_annotation_box(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    pinned_footer: bool,
) {
    let Some(ref floating) = state.floating_annotation else {
        return;
    };
    let anchor = pos2(floating.anchor_pos[0] + 8.0, floating.anchor_pos[1] + 10.0);
    let opened_frame = floating.opened_frame;
    let dock_h = compact_dock_height(view);
    let bottom_inset = if pinned_footer {
        ui.ctx()
            .data(|d| d.get_temp::<f32>(egui::Id::new("lab_compact_bottom_total_h")))
            .unwrap_or_else(|| dock_h + compact_footer_min_height(state, view))
    } else {
        dock_h + 12.0
    };
    let box_w = 320.0_f32.min((ui.ctx().screen_rect().width() - 16.0).max(220.0));
    let height_key = egui::Id::new("lab_floating_annotation_h");
    let cached_h = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(height_key))
        .unwrap_or(186.0)
        .clamp(120.0, 320.0);
    let pos = clamp_floating_box_pos(anchor, vec2(box_w, cached_h), ui.ctx().screen_rect(), bottom_inset);

    let mut close_box = false;
    let mut pin_box = false;
    let mut area_rect = Rect::NOTHING;

    if let Some(ref mut floating) = state.floating_annotation {
        let area_resp = egui::Area::new(egui::Id::new("lab_floating_annotation_box"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .movable(false)
            .interactable(true)
            .show(ui.ctx(), |ui| {
                Frame::default()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.5_f32, p.accent.gamma_multiply(0.85)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(12))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(if p.dark { 110 } else { 42 }),
                    })
                    .show(ui, |ui| {
                        let inner_w = (box_w - 24.0).max(180.0);
                        ui.set_min_width(inner_w);
                        ui.set_max_width(inner_w);

                        ui.horizontal(|ui| {
                            let heading = if floating.quote.is_empty() {
                                "Add note"
                            } else {
                                "Annotate selection"
                            };
                            ui.label(RichText::new(heading).size(12.5).strong().color(p.fg));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (x_rect, x_resp) =
                                    ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                                x_resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        "Close annotation box",
                                    )
                                });
                                if x_resp.hovered() {
                                    ui.painter().rect_filled(
                                        x_rect,
                                        CornerRadius::same(6),
                                        p.surface2,
                                    );
                                }
                                if x_resp.has_focus() {
                                    ui.painter().rect_stroke(
                                        x_rect.expand(2.0),
                                        CornerRadius::same(6),
                                        Stroke::new(2.0_f32, p.accent),
                                        StrokeKind::Outside,
                                    );
                                }
                                widgets::draw_close_x(
                                    ui.painter(),
                                    x_rect,
                                    if x_resp.hovered() { p.fg } else { p.muted },
                                );
                                if x_resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Close (Esc)")
                                    .clicked()
                                {
                                    close_box = true;
                                }
                            });
                        });

                        if !floating.quote.is_empty() {
                            ui.add_space(6.0);
                            Frame::default()
                                .fill(p.surface2)
                                .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.45)))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width((inner_w - 16.0).max(120.0));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("“{}”", floating.quote))
                                                .size(11.5)
                                                .color(p.muted),
                                        )
                                        .wrap(),
                                    );
                                });
                        }

                        ui.add_space(6.0);
                        let note_id = egui::Id::new(LAB_FLOATING_ANNOTATION_ID);
                        let pin_hotkey = ui.memory(|m| m.has_focus(note_id))
                            && ui.input_mut(|i| {
                                i.consume_key(Modifiers::COMMAND, Key::Enter)
                                    || i.consume_key(Modifiers::CTRL, Key::Enter)
                            });
                        let resp = ui.add(
                            TextEdit::multiline(&mut floating.note)
                                .id(note_id)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(8, 6))
                                .hint_text(
                                    RichText::new(format!(
                                        "What should change here? (or speak with {})",
                                        view.hotkey_display
                                    ))
                                    .color(p.muted),
                                ),
                        );
                        if floating.needs_focus {
                            resp.request_focus();
                            floating.needs_focus = false;
                        }

                        ui.add_space(8.0);
                        let can_pin = !floating.note.trim().is_empty() && !busy;
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if widgets::primary_btn(ui, p, "Pin note", can_pin)
                                    .on_hover_text("Pin annotation (Ctrl+Enter)")
                                    .clicked()
                                    || (pin_hotkey && can_pin)
                                {
                                    pin_box = true;
                                }
                                if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                                    close_box = true;
                                }
                            });
                        });
                    });
            });
        area_rect = area_resp.response.rect;
        ui.ctx().data_mut(|d| {
            d.insert_temp(height_key, area_rect.height());
            d.insert_temp(egui::Id::new("lab_floating_annotation_box_rect"), area_rect);
        });
    }

    if pin_box {
        if let Some(floating) = state.floating_annotation.take() {
            let formatted = format_selection_annotation(&floating.quote, &floating.note);
            if !formatted.is_empty() {
                state.custom_annotations.push(formatted);
            }
            state.draft_selection = None;
        }
    } else if close_box
        || (ui.ctx().cumulative_pass_nr() > opened_frame.saturating_add(1)
            && view.snap.phase != Phase::Recording
            && ui.ctx().input(|i| {
                i.pointer.primary_clicked()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|pos| !area_rect.contains(pos))
            }))
    {
        state.floating_annotation = None;
        state.draft_selection = None;
    }
}

fn render_save_favorite_prompt(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    has_draft: bool,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Save draft to Library", None, true, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let input_w = (ui.available_width() - 165.0).clamp(140.0, ui.available_width());
            let resp = ui.add(
                TextEdit::singleline(&mut state.save_fav_name)
                    .id(egui::Id::new(LAB_SAVE_FAV_NAME_ID))
                    .desired_width(input_w)
                    .margin(Margin::symmetric(10, 7))
                    .hint_text(RichText::new("Give this prompt a short name…").color(p.muted)),
            );
            let can_save = has_draft && !state.save_fav_name.trim().is_empty();
            let submitted = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (widgets::primary_btn(ui, p, "Save", can_save).clicked() || submitted) && can_save {
                actions.push(UiAction::LabSaveFavorite(
                    state.save_fav_name.trim().to_owned(),
                ));
            }
            if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                state.save_fav_open = false;
            }
        });
    });
}

fn lab_undo_message(undo: &crate::ui::LabUndoRecord) -> String {
    match undo {
        crate::ui::LabUndoRecord::DeletedArchived { title, .. } => {
            if title.trim().is_empty() {
                "Deleted archived draft".to_owned()
            } else {
                format!("Deleted archived “{}”", clip_text(title.trim(), 48))
            }
        }
        crate::ui::LabUndoRecord::DismissedWorkspaceRetained { .. }
        | crate::ui::LabUndoRecord::DismissedAppRetained { .. } => {
            "Dismissed recovery item".to_owned()
        }
    }
}

fn render_lab_undo_banner(
    ui: &mut Ui,
    p: &Palette,
    state: &LabUiState,
    actions: &mut Vec<UiAction>,
) {
    let Some(ref undo) = state.last_undo else {
        return;
    };
    let msg = lab_undo_message(undo);
    widgets::tinted_action_banner(
        ui,
        p,
        p.amber,
        CornerRadius::same(9),
        Margin::symmetric(12, 8),
        &msg,
        false,
        true,
        |ui, rtl| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if rtl {
                if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                    actions.push(UiAction::LabDismissUndo);
                }
                if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                    actions.push(UiAction::LabUndo);
                }
            } else {
                if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                    actions.push(UiAction::LabUndo);
                }
                if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                    actions.push(UiAction::LabDismissUndo);
                }
            }
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn render_lab_status_bars(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    has_fresh_grade: bool,
    is_paste_ready: bool,
    top_space: bool,
    actions: &mut Vec<UiAction>,
) {
    if state.last_undo.is_some() {
        if top_space {
            ui.add_space(8.0);
        }
        render_lab_undo_banner(ui, p, state, actions);
    }

    let undo_visible = state.last_undo.is_some();
    let pad_top = if undo_visible || top_space { 8.0 } else { 0.0 };

    if busy {
        let base = if state.busy_label.trim().is_empty() {
            "Working on your draft…".to_owned()
        } else {
            state.busy_label.clone()
        };
        let msg = if state.stream_chars > 0 {
            format!("{base} ({} chars)", state.stream_chars)
        } else {
            base
        };
        if pad_top > 0.0 {
            ui.add_space(pad_top);
        }
        Frame::default()
            .fill(blend(p.surface, p.accent, if p.dark { 0.10 } else { 0.06 }))
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.50)))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                    let max_w = (ui.available_width() - 80.0).max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(max_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_max_width(max_w);
                            ui.add(
                                egui::Label::new(RichText::new(msg).size(12.5).color(p.fg)).wrap(),
                            );
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                            actions.push(UiAction::LabCancel);
                        }
                    });
                });
            });
        return;
    }

    if let Some(err) = state.error.as_deref().filter(|e| !e.trim().is_empty()) {
        if pad_top > 0.0 {
            ui.add_space(pad_top);
        }
        let action_label = (!view.retained.is_empty()).then_some(if state.show_recovery {
            "Hide recovery"
        } else {
            "View recovery"
        });
        let mut clicked = false;
        widgets::tinted_action_banner(
            ui,
            p,
            p.rec,
            CornerRadius::same(9),
            Margin::symmetric(12, 8),
            err,
            false,
            action_label.is_some(),
            |ui, _rtl| {
                if let Some(btn_lbl) = action_label {
                    if widgets::secondary_btn(ui, p, btn_lbl, true).clicked() {
                        clicked = true;
                    }
                }
            },
        );
        if clicked {
            state.show_recovery = !state.show_recovery;
        }
        return;
    }

    if !state.status_note.trim().is_empty() {
        let kind = if state.status_kind.trim().is_empty() {
            "applied"
        } else {
            state.status_kind.trim()
        };
        let is_applied = kind == "applied";
        let tone = if is_applied { p.green } else { p.amber };
        let show_view_recovery = !view.retained.is_empty();
        if pad_top > 0.0 {
            ui.add_space(pad_top);
        }
        let action_label = if show_view_recovery {
            Some(if state.show_recovery {
                "Hide recovery"
            } else {
                "View recovery"
            })
        } else {
            None
        };
        if render_status_action_banner(ui, p, tone, &state.status_note, action_label) {
            state.show_recovery = !state.show_recovery;
        }
        return;
    }

    if !view.retained.is_empty() {
        let n = view.retained.len();
        let rec_msg = if state.unsaved_recovery {
            if n == 1 {
                "1 recovery item in memory only — could not be saved to disk; copy before closing."
                    .to_owned()
            } else {
                format!(
                    "{n} recovery items available (unsaved items in memory only — copy before closing)."
                )
            }
        } else if n == 1 {
            "1 saved rewrite or recovery item available.".to_owned()
        } else {
            format!("{n} saved rewrites and recovery items available.")
        };
        let toggle_lbl = if state.show_recovery {
            "Hide recovery"
        } else {
            "View recovery"
        };
        if pad_top > 0.0 {
            ui.add_space(pad_top);
        }
        if render_status_action_banner(ui, p, p.amber, &rec_msg, Some(toggle_lbl)) {
            state.show_recovery = !state.show_recovery;
        }
        return;
    }

    if top_space && has_fresh_grade {
        render_resting_gap_summary(ui, p, state, is_paste_ready);
    }
}

fn render_status_action_banner(
    ui: &mut Ui,
    p: &Palette,
    tone: Color32,
    message: &str,
    action_label: Option<&str>,
) -> bool {
    let mut clicked = false;
    widgets::tinted_action_banner(
        ui,
        p,
        tone,
        CornerRadius::same(9),
        Margin::symmetric(12, 8),
        message,
        true,
        action_label.is_some(),
        |ui, _rtl| {
            if let Some(btn_lbl) = action_label {
                if widgets::secondary_btn(ui, p, btn_lbl, true).clicked() {
                    clicked = true;
                }
            }
        },
    );
    clicked
}

fn render_resting_gap_summary(
    ui: &mut Ui,
    p: &Palette,
    state: &LabUiState,
    is_paste_ready: bool,
) {
    let gap_n = state.assessment.as_ref().map_or(0, |a| a.gaps.len());
    let gap_txt = if is_paste_ready {
        match gap_n {
            0 => "Ready to copy · no gaps found".to_owned(),
            1 => "Ready to copy · 1 optional polish suggestion".to_owned(),
            n => format!("Ready to copy · {n} optional polish suggestions"),
        }
    } else {
        match gap_n {
            0 => "Feedback ready · no gaps found".to_owned(),
            1 => "Feedback ready · 1 gap".to_owned(),
            n => format!("Feedback ready · {n} gaps"),
        }
    };
    ui.add_space(8.0);
    ui.label(RichText::new(gap_txt).size(12.5).color(p.muted));
}

fn render_annotations_margin(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    has_draft: bool,
    busy: bool,
    panel_w: f32,
    actions: &mut Vec<UiAction>,
) {
    let is_paste_ready = is_paste_ready_assessment(state.assessment.as_ref());
    let is_optional_polish = is_paste_ready && !state.assessment_stale;
    let gaps: Vec<String> = state
        .assessment
        .as_ref()
        .map(|a| a.gaps.clone())
        .unwrap_or_default();
    let total_count = gaps.len() + state.custom_annotations.len();
    let show_stale_tag = state.assessment_stale && state.assessment.is_some();

    let inner_w = panel_w.max(160.0);
    ui.vertical(|ui| {
        ui.set_min_width(inner_w);
        ui.set_max_width(inner_w);

            let section_title = if is_optional_polish {
                "Optional polish"
            } else {
                "Annotations"
            };
            let count_tint = if is_optional_polish && state.selected_gaps.is_empty() && state.custom_annotations.is_empty() {
                None
            } else {
                Some(p.accent)
            };

            // Header: "Annotations" / "Optional polish" + count + stale tag + "Check" / "Re-check"
            let inline_stale_tag = show_stale_tag && inner_w >= 275.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(section_title).size(12.5).strong().color(p.fg));
                if total_count > 0 {
                    widgets::hoverable_badge(ui, p, &total_count.to_string(), count_tint)
                        .on_hover_text("Review annotations and pinned notes");
                }
                if inline_stale_tag {
                    widgets::badge(ui, p, "Outdated · edited", Some(p.amber));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let check_label = if state.assessment.is_some() {
                        "Re-check"
                    } else {
                        "Check"
                    };
                    if widgets::ghost_btn(ui, p, check_label, has_draft && !busy)
                        .on_hover_text("Check readiness and refresh review annotations")
                        .on_disabled_hover_text(if busy {
                            "Wait for the active pass to finish"
                        } else {
                            "Write or dictate a draft first"
                        })
                        .clicked()
                    {
                        actions.push(UiAction::LabScoreDraft);
                    }
                });
            });
            if show_stale_tag && !inline_stale_tag {
                ui.add_space(3.0);
                widgets::badge(ui, p, "Outdated · edited", Some(p.amber));
            }

            ui.add_space(6.0);
            let mut remove_custom: Option<usize> = None;
            let prev_gaps = state.selected_gaps.clone();
            let prev_custom_len = state.custom_annotations.len();

            if total_count == 0 {
                let empty_msg = if !has_draft {
                    "Write or dictate a draft to refine or check readiness."
                } else if is_paste_ready && !state.assessment_stale {
                    "Ready as written — keep original and copy, or add a note below for Refine."
                } else if state.assessment.is_some() && !state.assessment_stale {
                    "No annotations returned for this check — add a note below for Refine, or click Re-check."
                } else {
                    "Click Check for review annotations, or add a note below for Refine."
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(empty_msg)
                            .size(widgets::type_scale::CAPTION)
                            .line_height(Some(17.0))
                            .color(p.muted),
                    )
                    .wrap(),
                );
            } else {
                // Let annotation/optional-polish cards expand vertically with content inside the page's outer ScrollArea.
                render_annotation_cards_list(
                    ui,
                    p,
                    state,
                    &gaps,
                    inner_w,
                    is_optional_polish,
                    &mut remove_custom,
                );
            }

            if let Some(idx) = remove_custom {
                if idx < state.custom_annotations.len() {
                    state.custom_annotations.remove(idx);
                    state.expanded_annotations.clear();
                }
            }

            ui.add_space(8.0);
            let note_id = egui::Id::new(LAB_ANNOTATION_DRAFT_ID);
            let add_pressed = ui.memory(|m| m.has_focus(note_id))
                && ui.input_mut(|i| {
                    i.consume_key(egui::Modifiers::COMMAND, Key::Enter)
                        || i.consume_key(egui::Modifiers::CTRL, Key::Enter)
                });
            let _note_resp = ui.add(
                TextEdit::multiline(&mut state.annotation_draft)
                    .id(note_id)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(8, 6))
                    .hint_text(
                        RichText::new("+ Add inline note or edit request…").color(p.muted),
                    ),
            );

            ui.add_space(6.0);
            let draft_note = state.annotation_draft.trim().to_owned();
            if widgets::secondary_btn(ui, p, "+ Pin note", !draft_note.is_empty() && !busy)
                .on_hover_text("Add as a review note above (Ctrl+Enter)")
                .clicked()
                || (add_pressed && !draft_note.is_empty() && !busy)
            {
                state.custom_annotations.push(draft_note);
                state.annotation_draft.clear();
            }
            ui.add_space(4.0);
            if state.selected_gaps != prev_gaps || state.custom_annotations.len() != prev_custom_len {
                actions.push(UiAction::LabPreviewInputsChanged);
            }
            let target_btn = "Refine";
            ui.label(
                RichText::new(format!("Checked items & typed notes apply on {target_btn}"))
                    .size(11.5)
                    .color(p.faint),
            );
    });
}

fn paint_card_chevron(painter: &egui::Painter, center: Pos2, expanded: bool, color: Color32) {
    let pts = if expanded {
        vec![
            pos2(center.x - 4.0, center.y - 2.0),
            pos2(center.x + 4.0, center.y - 2.0),
            pos2(center.x, center.y + 3.0),
        ]
    } else {
        vec![
            pos2(center.x - 2.5, center.y - 4.0),
            pos2(center.x + 3.0, center.y),
            pos2(center.x - 2.5, center.y + 4.0),
        ]
    };
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub(crate) fn unchecked_checkbox_border_color(p: &Palette) -> Color32 {
    blend(p.line, p.fg, 0.38)
}

fn render_annotation_cards_list(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    gaps: &[String],
    inner_w: f32,
    is_optional_polish: bool,
    remove_custom: &mut Option<usize>,
) {
    ui.spacing_mut().item_spacing.y = 6.0;
    let active_col = if is_optional_polish { p.accent } else { p.amber };
    let unchecked_cb_stroke = unchecked_checkbox_border_color(p);

    for (idx, gap) in gaps.iter().enumerate() {
        let included = state.selected_gaps.contains(&idx);
        let expanded = state.expanded_annotations.contains(&idx);
        let card_tint = if included {
            blend(p.surface, active_col, if p.dark { 0.10 } else { 0.06 })
        } else {
            p.bg
        };
        let border_col = if included {
            blend(p.line_soft(), active_col, 0.55)
        } else {
            p.line_soft()
        };

        let mut toggle_expand = false;
        let mut cb_hit_out = Rect::NOTHING;
        let mut body_hit_out = Rect::NOTHING;

        let card = Frame::default()
            .fill(card_tint)
            .stroke(Stroke::new(1.0_f32, border_col))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                let cw = (inner_w - 18.0).max(120.0);
                ui.set_min_width(cw);
                ui.set_max_width(cw);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // >= 28x28px interactive checkbox hit target with 16x16px visual box centered inside
                    let (cb_hit_rect, cb_resp) =
                        ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                    cb_hit_out = cb_hit_rect;
                    cb_resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, included, gap)
                    });
                    let box_rect = Rect::from_center_size(cb_hit_rect.center(), vec2(16.0, 16.0));
                    let cb_fill = if included {
                        active_col
                    } else if cb_resp.hovered() {
                        blend(p.surface2, p.accent, 0.14)
                    } else {
                        p.surface2
                    };
                    let cb_stroke = if included {
                        active_col
                    } else if cb_resp.hovered() {
                        p.accent
                    } else {
                        unchecked_cb_stroke
                    };
                    ui.painter()
                        .rect_filled(box_rect, CornerRadius::same(4), cb_fill);
                    ui.painter().rect_stroke(
                        box_rect,
                        CornerRadius::same(4),
                        Stroke::new(1.25_f32, cb_stroke),
                        StrokeKind::Inside,
                    );
                    if cb_resp.has_focus() {
                        ui.painter().rect_stroke(
                            box_rect.expand(3.0),
                            CornerRadius::same(6),
                            Stroke::new(2.0_f32, p.accent),
                            StrokeKind::Outside,
                        );
                    }
                    if included {
                        ui.painter().line_segment(
                            [
                                pos2(box_rect.left() + 3.8, box_rect.center().y + 0.4),
                                pos2(box_rect.center().x - 0.5, box_rect.bottom() - 3.8),
                            ],
                            Stroke::new(1.8_f32, p.accent_fg),
                        );
                        ui.painter().line_segment(
                            [
                                pos2(box_rect.center().x - 0.5, box_rect.bottom() - 3.8),
                                pos2(box_rect.right() - 3.2, box_rect.top() + 3.8),
                            ],
                            Stroke::new(1.8_f32, p.accent_fg),
                        );
                    }
                    if cb_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if included {
                            "Included in Refine (click to exclude)"
                        } else {
                            "Excluded from Refine (click to include)"
                        })
                        .clicked()
                    {
                        if included {
                            state.selected_gaps.remove(&idx);
                        } else {
                            state.selected_gaps.insert(idx);
                        }
                    }

                    // Full-width 2-line wrapped body + right-aligned chevron when expandable
                    let body_total_w = (cw - 28.0 - 6.0).max(72.0);
                    let clean_gap = gap.split_whitespace().collect::<Vec<_>>().join(" ");
                    let hover_hdr = if is_optional_polish {
                        ("Optional polish (click card to expand)", active_col)
                    } else {
                        ("Review annotation (click card to expand)", active_col)
                    };
                    let (b_rect, toggled) = render_expandable_card_body(
                        ui,
                        p,
                        &clean_gap,
                        gap,
                        if included { p.fg } else { p.muted },
                        body_total_w,
                        28.0,
                        expanded,
                        Some(hover_hdr),
                    );
                    body_hit_out = b_rect;
                    if toggled {
                        toggle_expand = true;
                    }
                });
            });

        // Clicking anywhere on the outer card padding (outside the checkbox) also toggles expand.
        let card_rect = card.response.rect;
        let pad_clicked = ui.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer.interact_pos().is_some_and(|pos| {
                    card_rect.contains(pos)
                        && !cb_hit_out.contains(pos)
                        && !body_hit_out.contains(pos)
                })
        });
        if toggle_expand || pad_clicked {
            if expanded {
                state.expanded_annotations.remove(&idx);
            } else {
                state.expanded_annotations.insert(idx);
            }
        }
    }

    for (c_idx, note) in state.custom_annotations.iter().enumerate() {
        let key = 10_000 + c_idx;
        let expanded = state.expanded_annotations.contains(&key);
        let mut toggle_expand = false;
        let mut del_hit_out = Rect::NOTHING;
        let mut body_hit_out = Rect::NOTHING;

        let card = Frame::default()
            .fill(blend(p.surface, p.accent, if p.dark { 0.12 } else { 0.08 }))
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.55)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                let cw = (inner_w - 18.0).max(120.0);
                ui.set_min_width(cw);
                ui.set_max_width(cw);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let body_total_w = (cw - 26.0 - 6.0).max(72.0);
                    let clean_note = format!(
                        "Note: {}",
                        note.split_whitespace().collect::<Vec<_>>().join(" ")
                    );
                    let (b_rect, toggled) = render_expandable_card_body(
                        ui,
                        p,
                        &clean_note,
                        &clean_note,
                        p.fg,
                        body_total_w,
                        26.0,
                        expanded,
                        None,
                    );
                    body_hit_out = b_rect;
                    if toggled {
                        toggle_expand = true;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let (del_rect, del_resp) =
                            ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                        del_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                "Remove note",
                            )
                        });
                        if del_resp.hovered() {
                            ui.painter()
                                .rect_filled(del_rect, CornerRadius::same(6), p.surface2);
                        }
                        if del_resp.has_focus() {
                            ui.painter().rect_stroke(
                                del_rect.expand(2.0),
                                CornerRadius::same(6),
                                Stroke::new(2.0_f32, p.accent),
                                StrokeKind::Outside,
                            );
                        }
                        widgets::draw_close_x(
                            ui.painter(),
                            del_rect,
                            if del_resp.hovered() { p.fg } else { p.muted },
                        );
                        del_hit_out = del_rect;
                        if del_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Remove note")
                            .clicked()
                        {
                            *remove_custom = Some(c_idx);
                        }
                    });
                });
            });

        let card_rect = card.response.rect;
        let pad_clicked = ui.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer.interact_pos().is_some_and(|pos| {
                    card_rect.contains(pos)
                        && !del_hit_out.contains(pos)
                        && !body_hit_out.contains(pos)
                })
        });
        if toggle_expand || pad_clicked {
            if expanded {
                state.expanded_annotations.remove(&key);
            } else {
                state.expanded_annotations.insert(key);
            }
        }
    }
}

fn render_archived_panel(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    if !state
        .archived
        .iter()
        .any(|item| item.id == state.selected_archived)
    {
        state.selected_archived = state
            .archived
            .first()
            .map(|item| item.id.clone())
            .unwrap_or_default();
    }
    let count_badge = format!("{} saved", state.archived.len());
    widgets::frame_titled(ui, p, "Archived drafts", Some(&count_badge), true, |ui| {
        let selected_item = state
            .archived
            .iter()
            .find(|item| item.id == state.selected_archived)
            .cloned();
        let selected_label = selected_item
            .as_ref()
            .map(|item| item.label.as_str())
            .unwrap_or("Select archived draft");
        let selected_text = selected_item
            .as_ref()
            .map(|item| item.text.trim())
            .unwrap_or("");

        ui.horizontal_wrapped(|ui| {
            let row_w = ui.max_rect().width();
            let combo_w = if row_w < 460.0 {
                row_w.clamp(150.0, 420.0)
            } else {
                (row_w - 265.0).clamp(150.0, 340.0)
            };
            widgets::bounded_combo(
                ui,
                "lab_archived_drafts",
                selected_label,
                Some(selected_label),
                combo_w,
                |ui| {
                    for item in &state.archived {
                        ui.selectable_value(
                            &mut state.selected_archived,
                            item.id.clone(),
                            &item.label,
                        );
                    }
                },
            );

            let has_sel = !state.selected_archived.is_empty();
            if widgets::ghost_btn(ui, p, "Copy", has_sel && !selected_text.is_empty()).clicked() {
                actions.push(UiAction::CopyText(
                    selected_item.as_ref().map(|i| i.text.clone()).unwrap_or_default(),
                    "Copied archived draft",
                ));
            }
            if widgets::secondary_btn(ui, p, "Restore", has_sel && !busy).clicked() {
                state.show_archived = false;
                actions.push(UiAction::LabRestoreArchived(
                    state.selected_archived.clone(),
                ));
            }
            if widgets::danger_btn(ui, p, "Delete", has_sel && !busy).clicked() {
                actions.push(UiAction::LabDeleteArchived(
                    state.selected_archived.clone(),
                ));
            }
            if ui.available_width() >= 70.0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                        state.show_archived = false;
                    }
                });
            } else if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                state.show_archived = false;
            }
        });

        if !selected_text.is_empty() {
            ui.add_space(8.0);
            Frame::default()
                .fill(p.bg)
                .stroke(Stroke::new(1.0_f32, p.line_soft()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt("lab_archived_preview_scroll")
                        .max_height(130.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(selected_text)
                                        .size(12.5)
                                        .line_height(Some(18.0))
                                        .color(p.muted),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        });
                });
        }
    });
}

fn render_expandable_card_body(
    ui: &mut Ui,
    p: &Palette,
    clean_text: &str,
    raw_text: &str,
    text_col: Color32,
    body_total_w: f32,
    min_h: f32,
    expanded: bool,
    hover_heading: Option<(&str, Color32)>,
) -> (Rect, bool) {
    let text_fmt = egui::TextFormat {
        font_id: FontId::proportional(12.0),
        line_height: Some(17.0),
        color: text_col,
        ..Default::default()
    };
    let probe_w = (body_total_w - 14.0).max(56.0);
    let is_expandable = ui.fonts(|f| {
        let mut probe_job =
            egui::text::LayoutJob::single_section(clean_text.to_owned(), text_fmt.clone());
        probe_job.wrap = egui::text::TextWrapping {
            max_width: probe_w,
            max_rows: usize::MAX,
            break_anywhere: false,
            overflow_character: None,
        };
        f.layout_job(probe_job).rows.len() > 2
    });
    let text_w = if is_expandable { probe_w } else { body_total_w };
    let galley = ui.fonts(|f| {
        let mut job = egui::text::LayoutJob::single_section(clean_text.to_owned(), text_fmt);
        job.wrap = egui::text::TextWrapping {
            max_width: text_w,
            max_rows: if expanded { usize::MAX } else { 2 },
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        f.layout_job(job)
    });

    let body_h = (galley.size().y + 4.0).max(min_h);
    let (body_rect, body_resp) = ui.allocate_exact_size(vec2(body_total_w, body_h), Sense::click());
    body_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, clean_text)
    });
    let text_y = if galley.rows.len() <= 1 {
        body_rect.center().y - galley.size().y * 0.5
    } else {
        body_rect.top() + 2.0
    };
    ui.painter()
        .galley(pos2(body_rect.left(), text_y), galley, text_col);
    if is_expandable {
        let chev_col = if body_resp.hovered() || body_resp.has_focus() {
            p.accent
        } else {
            p.muted
        };
        paint_card_chevron(
            ui.painter(),
            pos2(body_rect.right() - 5.0, body_rect.top() + min_h * 0.5),
            expanded,
            chev_col,
        );
    }
    if body_resp.has_focus() {
        ui.painter().rect_stroke(
            body_rect.expand(2.0),
            CornerRadius::same(5),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    let body_resp = if is_expandable || expanded {
        body_resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        body_resp
    };
    if is_expandable && !expanded {
        if let Some((hdr_txt, hdr_col)) = hover_heading {
            body_resp.clone().on_hover_ui(|ui| {
                ui.set_max_width(320.0);
                ui.label(RichText::new(hdr_txt).size(11.0).strong().color(hdr_col));
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(raw_text)
                            .size(12.5)
                            .line_height(Some(17.5))
                            .color(p.fg),
                    )
                    .wrap(),
                );
            });
        }
    }
    (body_rect, body_resp.clicked() && (is_expandable || expanded))
}

fn render_lab_recovery_panel(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    actions: &mut Vec<UiAction>,
) {
    let count_badge = format!("{} kept", view.retained.len());
    widgets::frame_titled(ui, p, "Recovery", Some(&count_badge), false, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Kept rewrites and unapplied text")
                    .size(12.0)
                    .color(p.muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                    state.show_recovery = false;
                }
            });
        });
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        let fill = blend(p.surface, p.amber, if p.dark { 0.09 } else { 0.06 });
        let heading_col = Palette::ensure_text_aa(p.amber, fill, p.fg);
        for (idx, (text, reason)) in view.retained.iter().enumerate() {
            Frame::default()
                .fill(fill)
                .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.amber, 0.50)))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let heading = if reason.trim().is_empty() {
                        "Saved recovery text".to_owned()
                    } else {
                        reason.trim().to_owned()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(heading).size(12.5).strong().color(heading_col),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(RichText::new(text).size(13.0).color(p.fg))
                            .wrap()
                            .selectable(true),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if widgets::secondary_btn(ui, p, "Load into draft", true).clicked() {
                            actions.push(UiAction::LabLoadRetained(idx));
                            state.show_recovery = false;
                        }
                        if widgets::secondary_btn(ui, p, "Copy", true).clicked() {
                            actions.push(UiAction::CopyText(
                                text.clone(),
                                "Copied recovery draft",
                            ));
                        }
                        if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                            actions.push(UiAction::DismissRetained(idx));
                        }
                    });
                });
        }
    });
}

pub(crate) fn fmt_half(v: f32) -> String {
    let snapped = (v * 2.0).round() / 2.0;
    if (snapped - snapped.round()).abs() < 0.05 {
        format!("{:.0}", snapped.round())
    } else {
        format!("{snapped:.1}")
    }
}

fn readiness_badge(
    p: &Palette,
    assess: Option<&LabAssessmentView>,
    stale: bool,
) -> (String, Option<Color32>) {
    if stale {
        if let Some(last) = assess
            .and_then(|a| a.score)
            .or_else(|| assess.and_then(|a| a.prev_score))
        {
            return (format!("Edited · unscored (last {}/10)", fmt_half(last)), None);
        }
        return ("Not checked".to_owned(), None);
    }
    let Some(a) = assess else {
        return ("Not checked".to_owned(), None);
    };
    let Some(score) = a.score else {
        return ("Not checked".to_owned(), None);
    };
    let s = fmt_half(score);
    let rev_prefix = a
        .evaluated_rev
        .map(|v| format!("v{v} · "))
        .unwrap_or_default();
    if is_paste_ready_assessment(Some(a)) {
        (format!("Ready as written · {rev_prefix}{s}/10"), Some(p.green))
    } else if score >= 6.0 {
        (format!("Keep refining · {rev_prefix}{s}/10"), Some(p.amber))
    } else {
        (format!("Needs detail · {rev_prefix}{s}/10"), Some(p.rec))
    }
}

fn score_tier_color(p: &Palette, score: f32) -> Color32 {
    if score >= 8.5 {
        p.green
    } else if score >= 6.0 {
        p.amber
    } else {
        p.rec
    }
}

fn criterion_tier_color(p: &Palette, value: f32) -> Color32 {
    if value >= 4.0 {
        p.green
    } else if value >= 3.0 {
        p.amber
    } else {
        p.rec
    }
}

fn score_delta_display(p: &Palette, score: f32, prev: f32) -> (String, Color32) {
    let delta = ((score - prev) * 2.0).round() / 2.0;
    let prev_s = fmt_half(prev);
    if delta > 0.05 {
        (format!("+{} vs prev ({prev_s}/10)", fmt_half(delta)), p.green)
    } else if delta < -0.05 {
        (format!("{} vs prev ({prev_s}/10)", fmt_half(delta)), p.rec)
    } else {
        (format!("unchanged ({prev_s}/10)"), p.muted)
    }
}

const DEFAULT_CRITERIA_LABELS: [&str; 6] = [
    "Clarity",
    "Constraints",
    "Context",
    "Format",
    "Success criteria",
    "Task",
];

fn criterion_display_label(raw: &str) -> String {
    let normalized = raw.trim().replace('_', " ");
    let mut chars = normalized.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(normalized.len());
            out.extend(first.to_uppercase());
            for ch in chars {
                out.extend(ch.to_lowercase());
            }
            out
        }
        None => String::new(),
    }
}

fn tooltip_border(p: &Palette) -> Color32 {
    blend(p.surface2, p.line, if p.dark { 0.38 } else { 0.55 })
}

fn tooltip_border_outer(p: &Palette) -> Color32 {
    blend(p.surface2, p.line, if p.dark { 0.85 } else { 0.90 })
}

fn compute_tooltip_pos(anchor: Rect, est_size: Vec2, bounds: Rect) -> Pos2 {
    let mut pos = pos2(anchor.left(), anchor.bottom() + 6.0);
    if pos.x + est_size.x > bounds.right() {
        pos.x = (bounds.right() - est_size.x).max(bounds.left());
    }
    if pos.x < bounds.left() {
        pos.x = bounds.left();
    }
    if pos.y + est_size.y > bounds.bottom() {
        let above_y = anchor.top() - 6.0 - est_size.y;
        if above_y >= bounds.top() {
            pos.y = above_y;
        } else {
            pos.y = (bounds.bottom() - est_size.y).max(bounds.top());
        }
    }
    if pos.y < bounds.top() {
        pos.y = bounds.top();
    }
    pos
}

#[allow(clippy::too_many_arguments)]
fn show_instant_score_tooltip(
    ui: &Ui,
    resp: &Response,
    p: &Palette,
    assess: Option<&LabAssessmentView>,
    stale: bool,
    pinned: &mut bool,
    toggled_this_frame: bool,
    force_open: bool,
) {
    let visible = resp.hovered() || resp.has_focus() || *pinned || force_open;
    if !visible || resp.rect.width() <= 0.0 || resp.rect.height() <= 0.0 {
        return;
    }
    let ctx = ui.ctx();
    let area_id = resp.id.with("score_tooltip_area");
    let size_id = area_id.with("last_size");
    let screen = ctx.screen_rect();
    let bounds = screen.shrink(12.0);
    let max_tooltip_w = 344.0_f32.min((screen.width() - 32.0).max(240.0));
    let est_size = ctx
        .data(|d| d.get_temp::<Vec2>(size_id))
        .unwrap_or_else(|| vec2(max_tooltip_w + 26.0, 260.0));
    let pos = compute_tooltip_pos(resp.rect, est_size, bounds);

    let area_resp = egui::Area::new(area_id)
        .order(egui::Order::Tooltip)
        .interactable(*pinned)
        .fixed_pos(pos)
        .constrain_to(bounds)
        .show(ctx, |ui| {
            Frame::default()
                .fill(p.surface2)
                .stroke(Stroke::new(1.0_f32, tooltip_border_outer(p)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(12))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 10],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha(if p.dark { 145 } else { 48 }),
                })
                .show(ui, |ui| {
                    render_score_breakdown_tooltip(ui, p, assess, stale);
                });
        });

    let actual_size = area_resp.response.rect.size();
    if actual_size.x > 0.0 && actual_size.y > 0.0 {
        let prev = ctx.data(|d| d.get_temp::<Vec2>(size_id));
        if prev.is_none_or(|p_sz| (p_sz - actual_size).length_sq() > 1.0) {
            ctx.data_mut(|d| d.insert_temp(size_id, actual_size));
            ctx.request_repaint();
        }
    }

    if *pinned && !toggled_this_frame {
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|click_pos| {
                    !area_resp.response.rect.contains(click_pos)
                        && !resp.rect.expand(4.0).contains(click_pos)
                })
        });
        if clicked_outside {
            *pinned = false;
        }
    }
}

fn render_tooltip_divider(ui: &mut Ui, p: &Palette, width: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .line_segment([r.left_center(), r.right_center()], Stroke::new(1.0_f32, tooltip_border(p)));
    r
}

fn render_tooltip_banner(
    ui: &mut Ui,
    p: &Palette,
    outer_w: f32,
    add_contents: impl FnOnce(&mut Ui),
) -> Rect {
    // egui Frame layout width = inner_w + margin (20px) + stroke (2px for 1px stroke).
    let inner_w = (outer_w - 22.0).max(160.0);
    let row_h = 20.0_f32;
    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, tooltip_border(p)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            ui.allocate_ui_with_layout(
                vec2(inner_w, row_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_height(row_h);
                    ui.set_max_height(row_h);
                    ui.spacing_mut().item_spacing.x = 5.0;
                    add_contents(ui);
                },
            );
        })
        .response
        .rect
}

struct PipTileGeometry {
    tile_rect: Rect,
    label_rect: Rect,
    name_rect: Rect,
    val_rect: Rect,
    pip_rect: Rect,
}

fn render_pip_tile(
    ui: &mut Ui,
    p: &Palette,
    outer_w: f32,
    name: &str,
    value: Option<f32>,
    highlight_weak: bool,
) -> PipTileGeometry {
    let (val_text, val_color, tier_opt, is_weak) = match value {
        Some(v) => {
            let clamped = v.clamp(0.0, 5.0);
            let tier = criterion_tier_color(p, clamped);
            (
                format!("{}/5", fmt_half(clamped)),
                tier,
                Some(tier),
                highlight_weak && clamped < 4.0,
            )
        }
        None => ("--/5".to_owned(), p.muted, None, false),
    };
    let base_border = tooltip_border(p);
    let fill = match (is_weak, tier_opt) {
        (true, Some(tier)) => blend(p.surface, tier, if p.dark { 0.14 } else { 0.09 }),
        _ => p.surface,
    };
    let stroke_col = match (is_weak, tier_opt) {
        (true, Some(tier)) => blend(base_border, tier, if p.dark { 0.55 } else { 0.65 }),
        _ => base_border,
    };
    let empty_pip_stroke = blend(p.surface2, p.line, if p.dark { 0.30 } else { 0.45 });
    // egui Frame layout width = inner_w + margin (16px) + stroke (2px for 1px stroke).
    let inner_w = (outer_w - 18.0).max(80.0);
    let display_name = criterion_display_label(name);

    let frame_resp = Frame::default()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke_col))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 7))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                let label_font = FontId::proportional(11.5);
                let val_font = FontId::monospace(11.5);
                let label_col = if value.is_some() { p.fg } else { p.muted };

                let val_galley =
                    ui.painter()
                        .layout_no_wrap(val_text.clone(), val_font.clone(), val_color);
                let label_h = ui.fonts(|f| f.row_height(&label_font));
                let row_h = label_h.max(val_galley.size().y).max(16.0);
                let (header_rect, _) =
                    ui.allocate_exact_size(vec2(inner_w, row_h), Sense::hover());

                let name_max_w = (inner_w - val_galley.size().x - 6.0).max(24.0);
                let name_galley = widgets::layout_clipped_legend(
                    ui.painter(),
                    &display_name,
                    label_font,
                    label_col,
                    name_max_w,
                );
                let name_pos = pos2(
                    header_rect.left(),
                    header_rect.center().y - name_galley.size().y * 0.5,
                );
                let val_pos = pos2(
                    header_rect.right() - val_galley.size().x,
                    header_rect.center().y - val_galley.size().y * 0.5,
                );
                let name_rect = Rect::from_min_size(name_pos, name_galley.size());
                let val_rect = Rect::from_min_size(val_pos, val_galley.size());

                let painter = ui.painter();
                painter.galley(name_pos, name_galley, label_col);
                painter.galley(val_pos, val_galley, val_color);

                ui.add_space(5.0);
                let pip_area_w = inner_w;
                let pip_h = 6.0_f32;
                let (pips_rect, _) =
                    ui.allocate_exact_size(vec2(pip_area_w, pip_h), Sense::hover());
                let painter = ui.painter();
                let pip_gap = 3.5_f32;
                let pip_w = ((pip_area_w - pip_gap * 4.0) / 5.0).max(4.0);
                let filled_val = value.map_or(0.0, |v| v.clamp(0.0, 5.0));
                for i in 0..5u32 {
                    let r = Rect::from_min_size(
                        pos2(
                            pips_rect.left() + i as f32 * (pip_w + pip_gap),
                            pips_rect.top(),
                        ),
                        vec2(pip_w, pip_h),
                    );
                    let threshold = i as f32;
                    if filled_val >= threshold + 0.75 {
                        painter.rect_filled(r, CornerRadius::same(2), val_color);
                    } else if filled_val >= threshold + 0.25 {
                        painter.rect_filled(r, CornerRadius::same(2), p.surface2);
                        let half_r = Rect::from_min_size(r.min, vec2(r.width() * 0.5, r.height()));
                        painter.rect_filled(half_r, CornerRadius::same(2), val_color);
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(2),
                            Stroke::new(1.0_f32, empty_pip_stroke),
                            StrokeKind::Inside,
                        );
                    } else {
                        painter.rect_filled(r, CornerRadius::same(2), p.surface2);
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(2),
                            Stroke::new(1.0_f32, empty_pip_stroke),
                            StrokeKind::Inside,
                        );
                    }
                }
                (header_rect, name_rect, val_rect, pips_rect)
            })
            .inner
        });
    let (label_rect, name_rect, val_rect, pip_rect) = frame_resp.inner;
    PipTileGeometry {
        tile_rect: frame_resp.response.rect,
        label_rect,
        name_rect,
        val_rect,
        pip_rect,
    }
}

fn render_tooltip_callout(
    ui: &mut Ui,
    p: &Palette,
    outer_w: f32,
    prefix: Option<&str>,
    text: &str,
    glyph: &str,
) -> Rect {
    // egui Frame layout width = inner_w + margin (16px) + stroke (2px for 1px stroke).
    let inner_w = (outer_w - 18.0).max(120.0);
    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, tooltip_border(p)))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 7))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);
                ui.horizontal_top(|ui| {
                    ui.set_min_width(inner_w);
                    ui.set_max_width(inner_w);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(glyph).size(12.0).strong().color(p.accent));
                    let body_w = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        vec2(body_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_max_width(body_w);
                            let mut job = egui::text::LayoutJob::default();
                            if let Some(lbl) = prefix {
                                job.append(
                                    lbl,
                                    0.0,
                                    egui::TextFormat {
                                        font_id: FontId::new(11.5, FontFamily::Name("semibold".into())),
                                        color: p.muted,
                                        ..Default::default()
                                    },
                                );
                            }
                            job.append(
                                text,
                                0.0,
                                egui::TextFormat {
                                    font_id: FontId::proportional(11.5),
                                    color: p.fg,
                                    ..Default::default()
                                },
                            );
                            ui.add(egui::Label::new(job).wrap());
                        },
                    );
                });
            });
        })
        .response
        .rect
}

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug)]
struct TooltipGeometry {
    equation_rect: Rect,
    tile_rects: Vec<Rect>,
    label_rects: Vec<Rect>,
    name_rects: Vec<Rect>,
    val_rects: Vec<Rect>,
    pip_rects: Vec<Rect>,
    callout_rect: Option<Rect>,
    divider_rect: Rect,
    footer_rect: Rect,
}

/// Concept 01 hover breakdown: Equation banner (`avg X.X/5 × 2 = Y/10`) + 2×3 discrete
/// pip matrix + top gap + check footer, with clean stale / unscored fallbacks.
fn render_score_breakdown_tooltip(
    ui: &mut Ui,
    p: &Palette,
    assess: Option<&LabAssessmentView>,
    stale: bool,
) {
    let _ = render_score_breakdown_tooltip_inner(ui, p, assess, stale);
}

fn render_score_breakdown_tooltip_inner(
    ui: &mut Ui,
    p: &Palette,
    assess: Option<&LabAssessmentView>,
    stale: bool,
) -> TooltipGeometry {
    let max_tooltip_w = 344.0_f32.min((ui.ctx().screen_rect().width() - 32.0).max(240.0));
    let cols = if max_tooltip_w >= 290.0 { 2 } else { 1 };
    let gap_x = 6.0_f32;
    let tile_w = ((max_tooltip_w - gap_x * (cols - 1) as f32) / cols as f32).floor();
    let tooltip_w = tile_w * cols as f32 + gap_x * (cols - 1) as f32;

    ui.set_min_width(tooltip_w);
    ui.set_max_width(tooltip_w);
    ui.spacing_mut().item_spacing.y = 7.0;
    ui.spacing_mut().interact_size.y = 0.0;

    let mut tile_rects = Vec::new();
    let mut label_rects = Vec::new();
    let mut name_rects = Vec::new();
    let mut val_rects = Vec::new();
    let mut pip_rects = Vec::new();

    let scored_with_criteria = if !stale {
        assess.and_then(|a| a.score.filter(|_| !a.criteria.is_empty()).map(|s| (a, s)))
    } else {
        None
    };

    if let Some((a, score)) = scored_with_criteria {
        let sum: f32 = a.criteria.iter().map(|(_, v)| (*v).clamp(0.0, 5.0)).sum();
        let avg = sum / a.criteria.len() as f32;
        let op = if (avg * 2.0 - score).abs() <= 0.25 {
            "="
        } else {
            "~"
        };
        let score_col = score_tier_color(p, score);

        let equation_rect = render_tooltip_banner(ui, p, tooltip_w, |ui| {
            ui.label(
                RichText::new(format!("avg {avg:.1}/5"))
                    .font(FontId::monospace(11.5))
                    .strong()
                    .color(p.fg),
            );
            ui.label(
                RichText::new(format!("× 2 {op}"))
                    .font(FontId::monospace(11.5))
                    .color(p.faint),
            );
            widgets::badge(ui, p, &format!("{}/10", fmt_half(score)), Some(score_col));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.set_min_height(20.0);
                if let Some(prev) = a.prev_score {
                    let (delta_str, delta_col) = score_delta_display(p, score, prev);
                    ui.label(RichText::new(delta_str).size(11.0).strong().color(delta_col));
                } else {
                    ui.label(
                        RichText::new(format!("{} criteria · 1–5", a.criteria.len()))
                            .size(11.0)
                            .color(p.faint),
                    );
                }
            });
        });

        if let Some(reason) = a.ceiling_reason.as_deref().filter(|s| !s.trim().is_empty()) {
            render_tooltip_callout(ui, p, tooltip_w, Some("Score cap: "), reason, "!");
        }

        let min_val = a
            .criteria
            .iter()
            .map(|(_, v)| (*v).clamp(0.0, 5.0))
            .fold(5.0_f32, f32::min);
        for chunk in a.criteria.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.set_min_width(tooltip_w);
                ui.set_max_width(tooltip_w);
                ui.spacing_mut().item_spacing.x = gap_x;
                for (name, val) in chunk {
                    let clamped = (*val).clamp(0.0, 5.0);
                    let geom = render_pip_tile(
                        ui,
                        p,
                        tile_w,
                        name,
                        Some(clamped),
                        (clamped - min_val).abs() < 0.05 && clamped < 4.5,
                    );
                    tile_rects.push(geom.tile_rect);
                    label_rects.push(geom.label_rect);
                    name_rects.push(geom.name_rect);
                    val_rects.push(geom.val_rect);
                    pip_rects.push(geom.pip_rect);
                }
            });
        }

        let callout_rect = a
            .gaps
            .first()
            .map(|first_gap| render_tooltip_callout(ui, p, tooltip_w, Some("Top gap: "), first_gap, "·"));

        let divider_rect = render_tooltip_divider(ui, p, tooltip_w);
        let footer_rect = ui
            .horizontal(|ui| {
                ui.set_min_width(tooltip_w);
                ui.set_max_width(tooltip_w);
                let left = if !a.by.trim().is_empty() {
                    format!("Checked by {}", a.by.trim())
                } else {
                    format!("{} criteria (1–5) × 2", a.criteria.len())
                };
                ui.label(RichText::new(left).size(11.0).color(p.faint));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (right, right_col) = match a.gaps.len() {
                        0 => ("No gaps flagged".to_owned(), p.green),
                        1 => ("1 gap".to_owned(), p.faint),
                        n => (format!("{n} gaps total"), p.faint),
                    };
                    ui.label(RichText::new(right).size(11.0).color(right_col));
                });
            })
            .response
            .rect;

        return TooltipGeometry {
            equation_rect,
            tile_rects,
            label_rects,
            name_rects,
            val_rects,
            pip_rects,
            callout_rect,
            divider_rect,
            footer_rect,
        };
    }

    // Scored without per-criterion breakdown (legacy/partial assessment)
    if !stale {
        if let Some(a) = assess {
            if let Some(score) = a.score {
                let score_col = score_tier_color(p, score);
                let equation_rect = render_tooltip_banner(ui, p, tooltip_w, |ui| {
                    widgets::badge(ui, p, &format!("Score {}/10", fmt_half(score)), Some(score_col));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.set_min_height(20.0);
                        if let Some(prev) = a.prev_score {
                            let (delta_str, delta_col) =
                                score_delta_display(p, score, prev);
                            ui.label(
                                RichText::new(delta_str)
                                    .size(11.0)
                                    .strong()
                                    .color(delta_col),
                            );
                        } else {
                            ui.label(RichText::new("Overall · 1–10").size(11.0).color(p.faint));
                        }
                    });
                });
                let summary_fallback = a.summary.trim();
                let callout_rect = Some(render_tooltip_callout(
                    ui,
                    p,
                    tooltip_w,
                    None,
                    a.gaps
                        .first()
                        .map(String::as_str)
                        .or_else(|| (!summary_fallback.is_empty()).then_some(summary_fallback))
                        .unwrap_or("6-criteria breakdown unavailable for this check."),
                    "·",
                ));
                let divider_rect = render_tooltip_divider(ui, p, tooltip_w);
                let footer_rect = ui
                    .horizontal(|ui| {
                        ui.set_min_width(tooltip_w);
                        ui.set_max_width(tooltip_w);
                        let left = if !a.by.trim().is_empty() {
                            format!("Checked by {}", a.by.trim())
                        } else {
                            "6 criteria (1–5) × 2".to_owned()
                        };
                        ui.label(RichText::new(left).size(11.0).color(p.faint));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new("Summary check").size(11.0).color(p.faint));
                        });
                    })
                    .response
                    .rect;
                return TooltipGeometry {
                    equation_rect,
                    tile_rects,
                    label_rects,
                    name_rects,
                    val_rects,
                    pip_rects,
                    callout_rect,
                    divider_rect,
                    footer_rect,
                };
            }
        }
    }

    // Stale or Not scored yet
    let prior_score = assess.and_then(|a| a.score).or_else(|| assess.and_then(|a| a.prev_score));
    let equation_rect = render_tooltip_banner(ui, p, tooltip_w, |ui| {
        ui.label(
            RichText::new("avg --/5")
                .font(FontId::monospace(11.5))
                .strong()
                .color(p.muted),
        );
        ui.label(
            RichText::new("× 2 =")
                .font(FontId::monospace(11.5))
                .color(p.faint),
        );
        widgets::badge(ui, p, "Not scored", None);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_height(20.0);
            if stale {
                let stale_text = match prior_score {
                    Some(prev) => format!("Stale (was {}/10)", fmt_half(prev)),
                    None => "Stale".to_owned(),
                };
                ui.label(
                    RichText::new(stale_text)
                        .size(11.0)
                        .strong()
                        .color(p.amber),
                );
            } else {
                ui.label(RichText::new("6 criteria · 1–5").size(11.0).color(p.faint));
            }
        });
    });

    let labels: Vec<&str> = match assess {
        Some(a) if !a.criteria.is_empty() => a.criteria.iter().map(|(n, _)| n.as_str()).collect(),
        _ => DEFAULT_CRITERIA_LABELS.to_vec(),
    };
    for chunk in labels.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.set_min_width(tooltip_w);
            ui.set_max_width(tooltip_w);
            ui.spacing_mut().item_spacing.x = gap_x;
            for name in chunk {
                let geom = render_pip_tile(ui, p, tile_w, name, None, false);
                tile_rects.push(geom.tile_rect);
                label_rects.push(geom.label_rect);
                name_rects.push(geom.name_rect);
                val_rects.push(geom.val_rect);
                pip_rects.push(geom.pip_rect);
            }
        });
    }

    let callout_msg = if stale {
        "Edit made after last check — click Check to refresh"
    } else {
        "Click Check to verify readiness across 6 criteria"
    };
    let callout_rect = Some(render_tooltip_callout(
        ui,
        p,
        tooltip_w,
        None,
        callout_msg,
        "•",
    ));

    let divider_rect = render_tooltip_divider(ui, p, tooltip_w);
    let footer_rect = ui
        .horizontal(|ui| {
            ui.set_min_width(tooltip_w);
            ui.set_max_width(tooltip_w);
            let left = match assess.map(|a| a.by.trim()).filter(|s| !s.is_empty()) {
                Some(by) if stale => format!("Last checked by {by}"),
                _ => "6 criteria (1–5) × 2".to_owned(),
            };
            let right = if stale {
                "Run Check to refresh"
            } else {
                "Not checked yet"
            };
            ui.label(RichText::new(left).size(11.0).color(p.faint));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(right).size(11.0).color(p.faint));
            });
        })
        .response
        .rect;

    TooltipGeometry {
        equation_rect,
        tile_rects,
        label_rects,
        name_rects,
        val_rects,
        pip_rects,
        callout_rect,
        divider_rect,
        footer_rect,
    }
}

fn draw_status_dot(ui: &mut Ui, color: Color32, pulse: bool, time_secs: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    let alpha = if pulse {
        0.55 + 0.45 * (time_secs * 3.0).sin().abs() as f32
    } else {
        1.0
    };
    ui.painter()
        .circle_filled(rect.center(), 4.0, color.gamma_multiply(alpha));
}

fn render_lab_cloud_model_combo(
    ui: &mut Ui,
    id: &str,
    provider: PromptProvider,
    settings: &Settings,
    width: f32,
    actions: &mut Vec<UiAction>,
) -> Response {
    let (current, presets): (&str, &[(&str, &str)]) = match provider {
        PromptProvider::Local => {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        PromptProvider::Anthropic => (settings.claude_model.as_str(), CLAUDE_MODEL_PRESETS),
        PromptProvider::OpenAi => (settings.openai_model.as_str(), OPENAI_MODEL_PRESETS),
        PromptProvider::Gemini => (settings.gemini_model.as_str(), GEMINI_MODEL_PRESETS),
    };
    widgets::bounded_combo(ui, id, current, Some(current), width, |ui| {
        for &(model_id, label) in presets {
            if ui.selectable_label(current == model_id, label).clicked() && current != model_id {
                match provider {
                    PromptProvider::Anthropic => {
                        actions.push(UiAction::SetClaudeModel(model_id.to_owned()));
                        actions.push(UiAction::FlushClaudeModel);
                    }
                    PromptProvider::OpenAi => {
                        actions.push(UiAction::SetOpenAiModel(model_id.to_owned()));
                    }
                    PromptProvider::Gemini => {
                        actions.push(UiAction::SetGeminiModel(model_id.to_owned()));
                    }
                    PromptProvider::Local => {}
                }
            }
        }
    })
    .response
}

fn provider_model_summary(
    provider: PromptProvider,
    local_model: &str,
    settings: &Settings,
) -> String {
    let model = provider.model_for_settings(local_model, settings).trim();
    match provider {
        PromptProvider::Local => {
            if model.is_empty() {
                "Local".to_owned()
            } else {
                model.to_owned()
            }
        }
        _ => {
            if model.is_empty() {
                provider.label().to_owned()
            } else {
                format!("{} ({model})", provider.label())
            }
        }
    }
}

fn short_time(when: &str) -> &str {
    let trimmed = when.trim();
    trimmed.rsplit_once(' ').map_or(trimmed, |(_, time)| time)
}

fn clip_text(text: &str, max_chars: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in normalized.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            return out;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{self, ThemeId};

    fn test_egui_ctx(theme: ThemeId) -> (egui::Context, Palette) {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts.families.insert(FontFamily::Name("semibold".into()), prop.clone());
        fonts.families.insert(FontFamily::Name("humanist".into()), prop);
        ctx.set_fonts(fonts);
        let p = theme.palette();
        theme::apply(&ctx, &p, 1.0);
        (ctx, p)
    }

    fn run_tooltip_geometry(
        theme: ThemeId,
        assess: Option<&LabAssessmentView>,
        stale: bool,
    ) -> TooltipGeometry {
        let (ctx, p) = test_egui_ctx(theme);
        let mut out: Option<TooltipGeometry> = None;
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw_input, |ctx| {
            egui::Area::new(egui::Id::new("tooltip_test_area"))
                .fixed_pos(pos2(40.0, 40.0))
                .show(ctx, |ui| {
                    Frame::default()
                        .fill(p.surface2)
                        .stroke(Stroke::new(1.0_f32, tooltip_border_outer(&p)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            out = Some(render_score_breakdown_tooltip_inner(ui, &p, assess, stale));
                        });
                });
        });
        out.expect("tooltip geometry should be captured")
    }

    fn sample_assessment(prev_score: Option<f32>) -> LabAssessmentView {
        LabAssessmentView {
            score: Some(8.5),
            prev_score,
            by: "gemma4:e2b".into(),
            summary: "Clear prompt with a couple of missing edge-case constraints.".into(),
            criteria: vec![
                ("clarity".into(), 5.0),
                ("constraints".into(), 3.5),
                ("context".into(), 4.0),
                ("format".into(), 4.5),
                ("success criteria".into(), 4.0),
                ("task".into(), 4.5),
            ],
            gaps: vec![
                "Add explicit max length or target audience constraints.".into(),
                "Specify fallback behavior when no files match.".into(),
            ],
            gap_tiers: Vec::new(),
            evaluated_rev: None,
            ready_as_written: false,
            ceiling_reason: None,
        }
    }

    #[test]
    fn criterion_display_label_formats_sentence_case() {
        assert_eq!(criterion_display_label("clarity"), "Clarity");
        assert_eq!(criterion_display_label("success criteria"), "Success criteria");
        assert_eq!(criterion_display_label("success_criteria"), "Success criteria");
        assert_eq!(criterion_display_label("TASK"), "Task");
    }

    #[test]
    fn readiness_badge_maps_color_tiers_and_half_point_formatting() {
        let p = ThemeId::Obsidian.palette();
        assert_eq!(fmt_half(8.0), "8");
        assert_eq!(fmt_half(8.5), "8.5");

        let mut a = sample_assessment(None);
        assert_eq!(
            readiness_badge(&p, Some(&a), false),
            ("Ready as written · 8.5/10".to_owned(), Some(p.green))
        );
        assert_eq!(
            readiness_badge(&p, Some(&a), true),
            ("Edited · unscored (last 8.5/10)".to_owned(), None)
        );

        // Even at 8.5 overall, a weak criterion (< 3.5) keeps the user refining.
        a.criteria[1].1 = 3.0;
        assert_eq!(
            readiness_badge(&p, Some(&a), false),
            ("Keep refining · 8.5/10".to_owned(), Some(p.amber))
        );

        a.score = Some(5.5);
        assert_eq!(
            readiness_badge(&p, Some(&a), false),
            ("Needs detail · 5.5/10".to_owned(), Some(p.rec))
        );
        assert_eq!(
            readiness_badge(&p, None, false),
            ("Not checked".to_owned(), None)
        );
        assert_eq!(
            readiness_badge(&p, None, true),
            ("Not checked".to_owned(), None)
        );
    }

    #[test]
    fn tooltip_layout_geometry_aligns_columns_and_pip_strips() {
        for (theme, prev_score, stale) in [
            (ThemeId::Obsidian, None, false),
            (ThemeId::Obsidian, Some(6.5), false),
            (ThemeId::WarmCharcoal, None, false),
            (ThemeId::Paper, None, false),
            (ThemeId::Obsidian, Some(8.0), true),
        ] {
            let assess = sample_assessment(prev_score);
            let geom = run_tooltip_geometry(theme, Some(&assess), stale);
            let eq_w = geom.equation_rect.width();

            assert!(
                (eq_w - 344.0).abs() <= 0.5,
                "{theme:?} prev={prev_score:?} stale={stale}: equation width {eq_w} != 344.0"
            );
            assert_eq!(geom.tile_rects.len(), 6);
            assert_eq!(geom.label_rects.len(), 6);
            assert_eq!(geom.name_rects.len(), 6);
            assert_eq!(geom.val_rects.len(), 6);
            assert_eq!(geom.pip_rects.len(), 6);

            let eq_left = geom.equation_rect.left();
            let eq_right = geom.equation_rect.right();

            // Each 2-column row matches equation banner left/right/width and has equal row heights
            // (specifically catching "Success criteria" vs "Task" on row 2).
            for row in 0..3 {
                let left = geom.tile_rects[row * 2];
                let right = geom.tile_rects[row * 2 + 1];
                let grid_row_w = right.right() - left.left();
                assert!(
                    (left.left() - eq_left).abs() <= 0.5
                        && (right.right() - eq_right).abs() <= 0.5,
                    "{theme:?} row {row}: edges ({}..{}) != eq ({eq_left}..{eq_right})",
                    left.left(),
                    right.right()
                );
                assert!(
                    (grid_row_w - 344.0).abs() <= 0.5,
                    "{theme:?} row {row}: grid_row_w {grid_row_w} != 344.0"
                );
                assert!(
                    (left.height() - right.height()).abs() <= 0.5,
                    "{theme:?} row {row}: mismatched heights {} vs {}",
                    left.height(),
                    right.height()
                );
                assert!(
                    left.height() < 55.0,
                    "{theme:?} row {row}: tile height {} inflated by interact_size.y",
                    left.height()
                );
            }

            // Callout, divider, and footer align flush (344.0px) with the equation banner and grid.
            let callout = geom.callout_rect.expect("callout should render");
            assert!(
                (callout.width() - 344.0).abs() <= 0.5
                    && (callout.left() - eq_left).abs() <= 0.5
                    && (callout.right() - eq_right).abs() <= 0.5,
                "{theme:?}: callout rect {:?} != eq ({eq_left}..{eq_right})",
                callout
            );
            assert!(
                (geom.divider_rect.width() - 344.0).abs() <= 0.5
                    && (geom.divider_rect.left() - eq_left).abs() <= 0.5
                    && (geom.divider_rect.right() - eq_right).abs() <= 0.5,
                "{theme:?}: divider rect {:?} != eq ({eq_left}..{eq_right})",
                geom.divider_rect
            );
            assert!(
                (geom.footer_rect.width() - 344.0).abs() <= 0.5
                    && (geom.footer_rect.left() - eq_left).abs() <= 0.5
                    && (geom.footer_rect.right() - eq_right).abs() <= 0.5,
                "{theme:?}: footer rect {:?} != eq ({eq_left}..{eq_right})",
                geom.footer_rect
            );

            // Tile header has name flush-left, val flush-right (gap >= 30px on "Clarity"),
            // and pip strip strictly below spanning full inner width (>= 100px).
            for idx in 0..6 {
                let tile = geom.tile_rects[idx];
                let lbl = geom.label_rects[idx];
                let name_r = geom.name_rects[idx];
                let val_r = geom.val_rects[idx];
                let pip = geom.pip_rects[idx];
                assert!(
                    (name_r.left() - lbl.left()).abs() <= 0.5
                        && (lbl.left() - (tile.left() + 9.0)).abs() <= 0.5,
                    "{theme:?} tile {idx}: name left {} / lbl left {} != tile inner left {}",
                    name_r.left(),
                    lbl.left(),
                    tile.left() + 9.0
                );
                assert!(
                    (val_r.right() - lbl.right()).abs() <= 0.5
                        && (lbl.right() - (tile.right() - 9.0)).abs() <= 0.5,
                    "{theme:?} tile {idx}: val right {} / lbl right {} != tile inner right {}",
                    val_r.right(),
                    lbl.right(),
                    tile.right() - 9.0
                );
                assert!(
                    (name_r.center().y - val_r.center().y).abs() <= 1.0,
                    "{theme:?} tile {idx}: vertical centers differ ({} vs {})",
                    name_r.center().y,
                    val_r.center().y
                );
                if idx == 0 {
                    let gap = val_r.left() - name_r.right();
                    assert!(
                        gap >= 30.0,
                        "{theme:?} Clarity tile gap {gap} < 30.0 (name={:?}, val={:?})",
                        name_r,
                        val_r
                    );
                }
                assert!(
                    lbl.height() < 24.0,
                    "{theme:?} tile {idx}: label height {} not single-line",
                    lbl.height()
                );
                assert!(
                    pip.top() > lbl.bottom(),
                    "{theme:?} tile {idx}: pip top {} is not below label bottom {}",
                    pip.top(),
                    lbl.bottom()
                );
                assert!(
                    pip.width() >= 100.0,
                    "{theme:?} tile {idx}: pip strip collapsed to width {}",
                    pip.width()
                );
            }
        }

        // Unscored draft & legacy score-without-criteria fallback also align flush to 344.0.
        let unscored = run_tooltip_geometry(ThemeId::Obsidian, None, false);
        assert!((unscored.equation_rect.width() - 344.0).abs() <= 0.5);
        assert_eq!(unscored.tile_rects.len(), 6);
        assert!((unscored.divider_rect.width() - 344.0).abs() <= 0.5);
        assert!((unscored.footer_rect.width() - 344.0).abs() <= 0.5);

        let legacy = LabAssessmentView {
            score: Some(7.0),
            prev_score: None,
            by: "claude".into(),
            summary: String::new(),
            criteria: Vec::new(),
            gaps: Vec::new(),
            ..Default::default()
        };
        let legacy_geom = run_tooltip_geometry(ThemeId::Paper, Some(&legacy), false);
        assert!((legacy_geom.equation_rect.width() - 344.0).abs() <= 0.5);
        assert!(
            (legacy_geom.callout_rect.expect("legacy callout").width() - 344.0).abs() <= 0.5
        );
        assert!((legacy_geom.divider_rect.width() - 344.0).abs() <= 0.5);
        assert!((legacy_geom.footer_rect.width() - 344.0).abs() <= 0.5);
    }

    #[test]
    fn instant_score_tooltip_anchors_below_and_flips_above_when_near_bottom() {
        let bounds = Rect::from_min_max(pos2(12.0, 12.0), pos2(908.0, 748.0));
        let est = vec2(368.0, 240.0);

        // Normal anchor near top-left of Draft card: opens directly below pill.
        let normal_pill = Rect::from_min_size(pos2(120.0, 120.0), vec2(74.0, 20.0));
        let p_normal = compute_tooltip_pos(normal_pill, est, bounds);
        assert_eq!(p_normal, pos2(120.0, 146.0));

        // Near bottom edge: flips cleanly above pill.
        let bottom_pill = Rect::from_min_size(pos2(120.0, 680.0), vec2(74.0, 20.0));
        let p_above = compute_tooltip_pos(bottom_pill, est, bounds);
        assert_eq!(p_above, pos2(120.0, 680.0 - 6.0 - 240.0));

        // Near right edge: clamps inside bounds.right().
        let right_pill = Rect::from_min_size(pos2(820.0, 120.0), vec2(74.0, 20.0));
        let p_right = compute_tooltip_pos(right_pill, est, bounds);
        assert_eq!(p_right, pos2(908.0 - 368.0, 146.0));

        // Frame 0 render with force_open = true opens the tooltip area immediately with 0ms delay.
        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let assess = sample_assessment(Some(6.0));
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
            ..Default::default()
        };
        let mut pill_resp_id: Option<egui::Id> = None;
        let mut pinned = false;
        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = widgets::hoverable_badge(ui, &p, "Paste ready · 8.5/10", Some(p.green));
                pill_resp_id = Some(resp.id);
                show_instant_score_tooltip(
                    ui,
                    &resp,
                    &p,
                    Some(&assess),
                    false,
                    &mut pinned,
                    false,
                    true,
                );
            });
        });
        let area_id = pill_resp_id.expect("pill id").with("score_tooltip_area");
        let last_size = ctx.data(|d| d.get_temp::<Vec2>(area_id.with("last_size")));
        let sz = last_size.expect("instant tooltip should render on frame 0 with force_open");
        assert!((sz.x - 370.0).abs() <= 1.0, "outer tooltip width {} != 370.0", sz.x);
    }

    #[test]
    fn draft_card_renders_option_b_split_and_stacks_on_compact() {
        let mut rendered_heights = Vec::new();
        for width in [920.0_f32, 480.0_f32] {
            let (ctx, p) = test_egui_ctx(ThemeId::Obsidian);
            let mut state = LabUiState {
                draft: "Review src/workspace.rs and fix the stale lock.".into(),
                assessment: Some(sample_assessment(Some(7.5))),
                selected_gaps: [0usize, 1usize].into_iter().collect(),
                custom_annotations: vec!["Keep existing tests green.".into()],
                ..Default::default()
            };
            let mut actions = Vec::new();
            let mut card_rect = Rect::NOTHING;
            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                ..Default::default()
            };
            let out = ctx.run(raw_input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let resp = ui.vertical(|ui| {
                        render_draft_card_with_tour(
                            ui,
                            &p,
                            &mut state,
                            false,
                            false,
                            None,
                            None,
                            &mut actions,
                        );
                    });
                    card_rect = resp.response.rect;
                });
            });
            assert!(
                !out.shapes.is_empty(),
                "draft card at width {width} must emit painted shapes"
            );
            assert!(
                card_rect.width() <= width + 1.0,
                "draft card width {} overflowed viewport {width}",
                card_rect.width()
            );
            assert!(
                card_rect.height() > 100.0,
                "draft card height {} collapsed unexpectedly at width {width}",
                card_rect.height()
            );
            rendered_heights.push(card_rect.height());
        }
        assert!(
            rendered_heights[1] > rendered_heights[0],
            "Compact 480px stacked draft card ({}) should render taller than 920px split card ({})",
            rendered_heights[1],
            rendered_heights[0]
        );
    }

    #[test]
    fn unified_lab_engineer_collects_checked_gaps_and_notes_without_modals() {
        let mut state = LabUiState {
            draft: "Explain how retry backoff works in src/cleanup.rs.".into(),
            assessment: Some(sample_assessment(Some(7.0))),
            assessment_stale: false,
            selected_gaps: [1usize].into_iter().collect(),
            custom_annotations: vec!["Keep examples in Rust.".into()],
            annotation_draft: "  Mention 429 Retry-After headers.  ".into(),
            show_more_menu: true,
            archived: vec![crate::ui::ArchivedDraftItem {
                id: "1".into(),
                label: "Archived draft".into(),
                ..Default::default()
            }],
            ..Default::default()
        };

        // Fresh assessment: collects only checked gap (#1) + pinned & unpinned notes joined by '\n'.
        match collect_lab_engineer_action(&state) {
            UiAction::LabEngineer { selected_gaps, note } => {
                assert_eq!(
                    selected_gaps,
                    vec!["Specify fallback behavior when no files match.".to_owned()]
                );
                assert_eq!(
                    note,
                    "Keep examples in Rust.\nMention 429 Retry-After headers."
                );
            }
            other => panic!("expected LabEngineer, got {other:?}"),
        }

        // Stale assessment: preserves checked review annotations alongside user notes so minor draft edits never drop selected items.
        state.assessment_stale = true;
        match collect_lab_engineer_action(&state) {
            UiAction::LabEngineer { selected_gaps, note } => {
                assert_eq!(
                    selected_gaps,
                    vec!["Specify fallback behavior when no files match.".to_owned()]
                );
                assert_eq!(
                    note,
                    "Keep examples in Rust.\nMention 429 Retry-After headers."
                );
            }
            other => panic!("expected LabEngineer, got {other:?}"),
        }

        // Full render_lab smoke pass across wide (920x760) and compact (480x760) viewports,
        // including outer ScrollArea, semantic pass callout, Library undo/close, and Models popover.
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = std::collections::VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let favs = vec![crate::storage::Favorite {
            name: "Bug triage".into(),
            text: "Investigate root cause and write regression test.".into(),
            when: "12:00".into(),
            uses: 2,
        }];
        let view = UiView {
            page: Page::Lab,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &favs,
            vocab_suggestions: &[],
            models: &[],
            ollama_available: true,
            mics: &[],
            model_status: &model_status,
            update_status: &update_status,
            api_keys_present: (false, false, false),
            elevenlabs_key_present: false,
            hotkey_display: "Ctrl + Space",
            hotkey_parts: &[],
            demo_recording: false,
            demo_score_tooltip: false,
            retained: &[],
            clipboard_recovery: false,
            assistant_reply: None,
            assistant_speaking: false,
            meeting_active: false,
            meeting_summarizing: false,
            file_import: &crate::engine::FileImportSnapshot::default(),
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
            feature_options_open: None,
            engine_popover_open: None,
        };

        state.status_note = "Pass kept v2 — rewrite scored lower (7.5 vs 8/10).".into();
        state.status_kind = "dropped".into();
        state.status_retained = true;
        state.show_library = true;
        state.show_models_popover = true;

        for (fresh, width) in [(false, 920.0), (true, 920.0), (true, 480.0)] {
            state.assessment_stale = !fresh;
            let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
            let mut actions = Vec::new();
            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                ..Default::default()
            };
            let out = ctx.run(raw_input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                    });
                });
            });
            assert!(
                !out.shapes.is_empty(),
                "Prompt Lab should render shapes cleanly at width {width}"
            );
        }
    }

    #[test]
    fn wcag_non_text_border_contrast_meets_three_to_one_across_all_twelve_themes() {
        fn rel_lum(c: Color32) -> f64 {
            let ch = |v: u8| {
                let s = v as f64 / 255.0;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        }
        fn contrast(a: Color32, b: Color32) -> f64 {
            let (l1, l2) = (rel_lum(a), rel_lum(b));
            let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
            (hi + 0.05) / (lo + 0.05)
        }

        for theme in ThemeId::ALL {
            let p = theme.palette();
            let cb_border = unchecked_checkbox_border_color(&p);
            let cr_surf2 = contrast(cb_border, p.surface2);
            let cr_bg = contrast(cb_border, p.bg);
            assert!(
                cr_surf2 >= 3.0 && cr_bg >= 3.0,
                "{theme:?}: unchecked checkbox border contrast ({cr_surf2:.2}:1 vs surface2, {cr_bg:.2}:1 vs bg) < 3.0:1"
            );
        }
    }

    #[test]
    fn compact_footer_keeps_cta_above_fold_wires_retained_recovery_and_omits_tofu_glyphs() {
        let mut settings = crate::storage::Settings::default();
        settings.layout = crate::theme::LayoutId::Compact;
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = std::collections::VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let retained_items = vec![(
            "Saved Step 1 rewrite text".to_owned(),
            "Canceled during readiness check; completed rewrite saved in recovery.".to_owned(),
        )];
        let view = UiView {
            page: Page::Lab,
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
            elevenlabs_key_present: false,
            hotkey_display: "Right Ctrl",
            hotkey_parts: &[],
            demo_recording: false,
            demo_score_tooltip: false,
            retained: &retained_items,
            clipboard_recovery: false,
            assistant_reply: None,
            assistant_speaking: false,
            meeting_active: false,
            meeting_summarizing: false,
            file_import: &crate::engine::FileImportSnapshot::default(),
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
            feature_options_open: None,
            engine_popover_open: None,
        };
        let long_draft = (1..=18)
            .map(|i| format!("Line {i}: keep this detailed coding requirement intact in the draft."))
            .collect::<Vec<_>>()
            .join("\n");
        let mut state = LabUiState {
            draft: long_draft,
            assessment: Some(sample_assessment(Some(7.5))),
            selected_gaps: [0usize, 1usize].into_iter().collect(),
            show_recovery: true,
            archived: vec![crate::ui::ArchivedDraftItem {
                id: "99".into(),
                label: "Old unrelated archive".into(),
                ..Default::default()
            }],
            ..Default::default()
        };

        assert!(use_pinned_lab_footer(settings.layout, 480.0));
        assert!(!use_pinned_lab_footer(crate::theme::LayoutId::Desk, 920.0));

        let (ctx, p) = test_egui_ctx(ThemeId::Obsidian);
        let mut actions = Vec::new();
        let mut footer_rect = Rect::NOTHING;
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            let pass_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            };
            out = ctx.run(pass_input, |ctx| {
                egui::TopBottomPanel::top("compact-rail")
                    .exact_height(54.0)
                    .show(ctx, |_ui| {});
                let footer_h = compact_footer_min_height(&state, &view);
                let f_resp = egui::TopBottomPanel::bottom("lab-compact-footer")
                    .resizable(false)
                    .min_height(footer_h)
                    .show(ctx, |ui| {
                        render_lab_compact_footer(ui, &p, &view, &mut state, &mut actions);
                    });
                footer_rect = f_resp.response.rect;
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab_with_footer_mode(ui, &p, &view, &mut state, true, &mut actions);
                    });
                });
            });
        }

        assert!(
            footer_rect.top() >= 400.0 && footer_rect.bottom() <= 760.0,
            "Compact pinned footer {:?} must stay strictly within 480x760 viewport",
            footer_rect
        );

        let mut all_texts = Vec::new();
        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, Pos2)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.job.text.clone(), t.pos));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect_texts(s, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &out.shapes {
            collect_texts(&clipped.shape, &mut all_texts);
        }
        assert!(
            !all_texts.iter().any(|(txt, _)| txt.contains('\u{25BE}') || txt.contains('\u{21BB}')),
            "No missing-glyph tofu characters (▾ / ↻) may appear in rendered shapes"
        );
        assert!(
            !all_texts.iter().any(|(txt, _)| txt.contains("View in Archived")),
            "Must never wire retained recovery to View in Archived"
        );
        assert!(
            all_texts.iter().any(|(txt, _)| txt.contains("Saved Step 1 rewrite text")),
            "Recovery panel must display view.retained text"
        );
        let refine_pos = all_texts
            .iter()
            .find(|(txt, _)| txt == "Refine")
            .map(|(_, pos)| *pos)
            .expect("Refine button must render");
        assert!(
            refine_pos.y > 680.0 && refine_pos.y < 760.0,
            "Refine CTA y={} must remain visible above the fold inside 480x760",
            refine_pos.y
        );
    }

    #[test]
    fn floating_annotation_helpers_handle_utf8_capping_clamping_and_refine() {
        let sample = "Say “hello”—then 🚀 launch!";
        assert_eq!(extract_char_slice(sample, 4, 15), "“hello”—the");
        assert_eq!(extract_char_slice(sample, 15, 4), "“hello”—the");

        let long_raw = format!("{}\n{}", "word ".repeat(30), "tail".repeat(30));
        let sanitized = sanitize_annotation_quote(&long_raw);
        assert!(!sanitized.contains('\n'));
        assert!(sanitized.chars().count() <= 180);
        assert!(sanitized.ends_with('…'));

        assert_eq!(
            format_selection_annotation("Keep \"strict\" boundaries\nhere", " Make concise "),
            "On \"Keep 'strict' boundaries here\": Make concise"
        );
        assert_eq!(format_selection_annotation("x", "   "), "");

        // Clamps above compact footer bottom inset inside 480x760.
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0));
        let clamped = clamp_floating_box_pos(pos2(450.0, 740.0), vec2(320.0, 186.0), screen, 112.0);
        assert!(clamped.x >= 8.0 && clamped.x + 320.0 <= 472.0);
        assert!(clamped.y >= 60.0 && clamped.y + 186.0 <= 760.0 - 112.0 - 8.0);

        let mut state = LabUiState {
            draft: "Prompt draft".into(),
            custom_annotations: vec!["Existing note".into()],
            floating_annotation: Some(FloatingAnnotationState {
                quote: "Prompt".into(),
                note: "Clarify constraints".into(),
                anchor_pos: [120.0, 220.0],
                opened_frame: 1,
                needs_focus: false,
            }),
            ..Default::default()
        };
        assert!(has_actionable_refine_input(&state));
        match collect_lab_engineer_action(&state) {
            UiAction::LabEngineer { note, .. } => {
                assert_eq!(note, "Existing note\nOn \"Prompt\": Clarify constraints");
            }
            other => panic!("expected LabEngineer, got {other:?}"),
        }

        state.custom_annotations.clear();
        assert!(has_actionable_refine_input(&state));
        state.floating_annotation.as_mut().unwrap().note = "   ".into();
        assert!(!has_actionable_refine_input(&state));
    }

    #[test]
    fn compute_line_diff_captures_edits_and_skips_identical_lines() {
        let diff = compute_line_diff("line 1\nold line\nline 3", "line 1\nnew line\nline 3");
        assert_eq!(
            diff,
            vec![
                DiffLine::Removed("old line".into()),
                DiffLine::Added("new line".into()),
            ]
        );
        assert!(compute_line_diff("same\n", "same\n").is_empty());
    }

    #[test]
    fn desk_refine_click_collects_unpinned_floating_note_before_outside_dismissal() {
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = std::collections::VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let view = UiView {
            page: Page::Lab,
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
            meeting_summarizing: false,
            file_import: &crate::engine::FileImportSnapshot::default(),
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
            feature_options_open: None,
            engine_popover_open: None,
        };

        let mut state = LabUiState {
            draft: "Write concise documentation.".into(),
            assessment: Some(sample_assessment(Some(7.0))),
            floating_annotation: Some(FloatingAnnotationState {
                quote: "concise documentation".into(),
                note: "Keep under 4 bullets".into(),
                anchor_pos: [60.0, 90.0],
                opened_frame: 0,
                needs_focus: false,
            }),
            ..Default::default()
        };

        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut actions = Vec::new();
        let mut out = egui::FullOutput::default();
        // Run two warmup passes so Refine coordinates are known and cumulative_pass_nr() > opened_frame + 1.
        for _ in 0..3 {
            actions.clear();
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                ..Default::default()
            };
            out = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                    });
                });
            });
        }

        // Locate rendered "Refine" text center.
        fn find_refine(shape: &egui::epaint::Shape) -> Option<Rect> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.job.text == "Refine" => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(find_refine),
                _ => None,
            }
        }
        let refine_rect = out
            .shapes
            .iter()
            .find_map(|c| find_refine(&c.shape))
            .expect("Refine button text must appear in Desk view");
        let click_pos = refine_rect.center();

        for events in [
            vec![egui::Event::PointerMoved(click_pos)],
            vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ] {
            actions.clear();
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                    });
                });
            });
        }

        let refined = actions.into_iter().find_map(|a| match a {
            UiAction::LabEngineer { note, .. } => Some(note),
            _ => None,
        });
        assert_eq!(
            refined.as_deref(),
            Some("On \"concise documentation\": Keep under 4 bullets"),
            "Clicking Refine in Desk mode must include open unpinned floating annotation before outside-click dismissal"
        );
    }

    #[test]
    fn right_click_preserves_selection_and_right_drag_opens_floating_annotation() {
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = std::collections::VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let view = UiView {
            page: Page::Lab,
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
            meeting_summarizing: false,
            file_import: &crate::engine::FileImportSnapshot::default(),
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
            feature_options_open: None,
            engine_popover_open: None,
        };

        // 1. Right-click drag across the draft text highlights and opens floating_annotation on release.
        let mut state = LabUiState {
            draft: "Write concise documentation for this API endpoint.".into(),
            ..Default::default()
        };
        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut actions = Vec::new();
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                ..Default::default()
            };
            out = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                });
            });
        }
        fn find_draft_line(shape: &egui::epaint::Shape) -> Option<Rect> {
            match shape {
                egui::epaint::Shape::Text(t)
                    if t.galley.job.text.contains("Write concise documentation") =>
                {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(find_draft_line),
                _ => None,
            }
        }
        let text_rect = out
            .shapes
            .iter()
            .find_map(|c| find_draft_line(&c.shape))
            .expect("Draft text galley must render");
        let drag_start = pos2(text_rect.left() + 8.0, text_rect.center().y);
        let drag_end = pos2((text_rect.left() + 140.0).min(text_rect.right() - 4.0), text_rect.center().y);

        for events in [
            vec![
                egui::Event::PointerMoved(drag_start),
                egui::Event::PointerButton {
                    pos: drag_start,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![egui::Event::PointerMoved(drag_end)],
            vec![
                egui::Event::PointerMoved(drag_end),
                egui::Event::PointerButton {
                    pos: drag_end,
                    button: egui::PointerButton::Secondary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ] {
            actions.clear();
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                });
            });
        }

        let floating = state
            .floating_annotation
            .as_ref()
            .expect("Right-click drag + release must open floating annotation box");
        assert!(!floating.quote.is_empty());
        assert!(
            ctx.memory(|m| m.has_focus(egui::Id::new(LAB_FLOATING_ANNOTATION_ID))),
            "Floating annotation note input must receive keyboard focus on right-drag release"
        );
        assert!(state.draft_selection.is_some());

        // 2. Classic left-drag selection + plain right-click preserves draft_selection and opens enabled "Annotate selection…" menu item.
        let (ctx2, p2) = test_egui_ctx(ThemeId::Paper);
        let mut state2 = LabUiState {
            draft: "Write concise documentation for this API endpoint.".into(),
            ..Default::default()
        };
        let mut out2 = egui::FullOutput::default();
        for _ in 0..2 {
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                ..Default::default()
            };
            out2 = ctx2.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p2, &view, &mut state2, false, &mut actions);
                });
            });
        }
        let text_rect2 = out2
            .shapes
            .iter()
            .find_map(|c| find_draft_line(&c.shape))
            .expect("Draft text galley must render in pass 2");
        let left_start = pos2(text_rect2.left() + 8.0, text_rect2.center().y);
        let left_end = pos2((text_rect2.left() + 140.0).min(text_rect2.right() - 4.0), text_rect2.center().y);
        // Perform real left-drag highlight first.
        for events in [
            vec![
                egui::Event::PointerMoved(left_start),
                egui::Event::PointerButton {
                    pos: left_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![egui::Event::PointerMoved(left_end)],
            vec![
                egui::Event::PointerMoved(left_end),
                egui::Event::PointerButton {
                    pos: left_end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ] {
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                events,
                ..Default::default()
            };
            let _ = ctx2.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p2, &view, &mut state2, false, &mut actions);
                });
            });
        }
        let selected_before = state2
            .draft_selection
            .as_ref()
            .map(|(_, _, s)| s.clone())
            .expect("Left-drag across draft must populate draft_selection");
        assert!(!selected_before.trim().is_empty());

        // Plain right-click (press + release at same point) inside selection/editor.
        for events in [
            vec![
                egui::Event::PointerMoved(left_end),
                egui::Event::PointerButton {
                    pos: left_end,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![
                egui::Event::PointerMoved(left_end),
                egui::Event::PointerButton {
                    pos: left_end,
                    button: egui::PointerButton::Secondary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![],
        ] {
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                events,
                ..Default::default()
            };
            out2 = ctx2.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p2, &view, &mut state2, false, &mut actions);
                });
            });
        }
        assert_eq!(
            state2.draft_selection.as_ref().map(|(_, _, s)| s.as_str()),
            Some(selected_before.as_str()),
            "Plain right-click must keep previously highlighted draft_selection intact"
        );
        fn has_text(shape: &egui::epaint::Shape, needle: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => t.galley.job.text == needle,
                egui::epaint::Shape::Vec(v) => v.iter().any(|s| has_text(s, needle)),
                _ => false,
            }
        }
        assert!(
            out2.shapes.iter().any(|c| has_text(&c.shape, "Annotate selection…")),
            "Right-click menu must offer enabled Annotate selection… with preserved highlight"
        );
    }

    #[test]
    fn optional_polish_panel_expands_vertically_to_show_all_items_without_clipping() {
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = std::collections::VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let view = UiView {
            page: Page::Lab,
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
            meeting_summarizing: false,
            file_import: &crate::engine::FileImportSnapshot::default(),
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
            feature_options_open: None,
            engine_popover_open: None,
        };
        let mut assessment = sample_assessment(Some(8.5));
        assessment.gaps = vec![
            "First polish item unique alpha".into(),
            "Second polish item unique beta".into(),
            "Third polish item unique gamma".into(),
        ];
        let mut state = LabUiState {
            draft: "Test prompt draft".into(),
            assessment: Some(assessment),
            ..Default::default()
        };

        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut actions = Vec::new();
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 760.0))),
                ..Default::default()
            };
            out = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                    });
                });
            });
        }

        let mut texts = Vec::new();
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.job.text.clone(), Rect::from_min_size(t.pos, t.galley.size())));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect(s, out);
                    }
                }
                _ => {}
            }
        }
        for c in &out.shapes {
            collect(&c.shape, &mut texts);
        }

        let r1 = texts
            .iter()
            .find(|(t, _)| t.contains("First polish item unique alpha"))
            .map(|(_, r)| *r)
            .expect("First optional polish item must be visible");
        let r2 = texts
            .iter()
            .find(|(t, _)| t.contains("Second polish item unique beta"))
            .map(|(_, r)| *r)
            .expect("Second optional polish item must be visible");
        let r3 = texts
            .iter()
            .find(|(t, _)| t.contains("Third polish item unique gamma"))
            .map(|(_, r)| *r)
            .expect("Third optional polish item must be visible");
        assert!(r3.bottom() > r2.bottom() && r2.bottom() > r1.bottom());
        assert!(
            r3.bottom() - r1.top() > 90.0,
            "Three optional polish cards must expand vertically instead of clipping to a single row"
        );
    }

    #[test]
    fn archived_panel_previews_full_text_without_overwriting_active_draft_and_copies() {
        let mut state = LabUiState {
            draft: "Current active prompt draft".into(),
            show_archived: true,
            archived: vec![crate::ui::ArchivedDraftItem {
                id: "42".into(),
                label: "Old archived title".into(),
                text: "Full archived body line 1.\nFull archived body line 2 with details.".into(),
            }],
            ..Default::default()
        };
        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 500.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_archived_panel(ui, &p, &mut state, false, &mut actions);
                });
            },
        );
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.job.text.clone(), Rect::from_min_size(t.pos, t.galley.size())));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect(&c.shape, &mut texts);
        }
        assert!(
            texts.iter().any(|(t, _)| t.contains("Full archived body line 2 with details.")),
            "Archived panel must display full read-only preview"
        );
        assert_eq!(state.draft, "Current active prompt draft");

        let copy_rect = texts
            .iter()
            .find(|(t, _)| t == "Copy")
            .map(|(_, r)| *r)
            .expect("Copy button must appear in archived panel");
        let click_pos = copy_rect.center();
        for events in [
            vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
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
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_archived_panel(ui, &p, &mut state, false, &mut actions);
                    });
                },
            );
        }
        assert!(actions.iter().any(|a| matches!(
            a,
            UiAction::CopyText(txt, "Copied archived draft") if txt.contains("Full archived body line 2 with details.")
        )));

        // Compact 448px bottom sheet width with an 80-char draft title must keep Delete and Close non-overlapping.
        let mut long_state = LabUiState {
            draft: "Current".into(),
            show_archived: true,
            archived: vec![crate::ui::ArchivedDraftItem {
                id: "99".into(),
                label: "Long archived draft title that runs up to eighty characters without stretching buttons".into(),
                text: "Preview body".into(),
            }],
            ..Default::default()
        };
        let compact_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(448.0, 400.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_archived_panel(ui, &p, &mut long_state, false, &mut actions);
                });
            },
        );
        let mut compact_texts = Vec::new();
        for c in &compact_out.shapes {
            collect(&c.shape, &mut compact_texts);
        }
        let del_rect = compact_texts
            .iter()
            .find(|(t, _)| t == "Delete")
            .map(|(_, r)| *r)
            .expect("Delete must render in Compact archived panel");
        let close_rect = compact_texts
            .iter()
            .find(|(t, _)| t == "Close")
            .map(|(_, r)| *r)
            .expect("Close must render in Compact archived panel");
        assert!(
            !del_rect.intersects(close_rect),
            "Delete {:?} and Close {:?} must not overlap at 448px Compact width",
            del_rect,
            close_rect
        );
    }

    #[test]
    fn screen_assistant_reply_card_renders_and_emits_actions() {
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
        let p = crate::theme::ThemeId::WarmCharcoal.palette();
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 1,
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
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let reply = crate::engine::AssistantReply {
            turn: 0,
            question: "What does this error mean?".into(),
            answer: "The build failed because the port is already in use.".into(),
            app_name: Some("VS Code".into()),
            scope_label: "Active window".into(),
            provider_label: "Gemini (gemini-3.5-flash-lite)".into(),
            tts_note: Some("Set ELEVENLABS_API_KEY to use ElevenLabs — spoke with Windows voice.".into()),
            error: None,
            streaming: false,
            incomplete: false,
        };
        let view = UiView {
            page: Page::Dictate,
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
            api_keys_present: (false, false, true),
            elevenlabs_key_present: false,
            hotkey_display: "Right Ctrl",
            hotkey_parts: &[],
            demo_recording: false,
            demo_score_tooltip: false,
            retained: &[],
            clipboard_recovery: false,
            assistant_reply: Some(&reply),
            assistant_speaking: true,
            meeting_active: false,
            meeting_summarizing: false,
            file_import: &crate::engine::FileImportSnapshot::default(),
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
            feature_options_open: None,
            engine_popover_open: None,
        };
        let mut dictate_ui = DictateUiState::default();
        let mut show_how = false;
        let mut recent_open = false;
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(460.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_dictate(
                            ui,
                            &p,
                            &view,
                            &mut dictate_ui,
                            &mut show_how,
                            &mut recent_open,
                            &mut actions,
                        );
                    });
                });
            },
        );
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect(&c.shape, &mut texts);
        }
        let joined = texts.join("\n");
        assert!(joined.contains("Screen Assistant"), "expected Screen Assistant heading");
        assert!(joined.contains("Stop speaking"), "expected Stop speaking button while speaking");
        assert!(joined.contains("To Prompt Lab"), "expected To Prompt Lab button");
        assert!(joined.contains("Ask screen"), "expected Ask screen button on Dictate hero");
        assert!(joined.contains("Ask screen - Active window - Local model"), "{joined}");
        assert!(!joined.contains("incomplete"), "a finished answer must not look cut off");
        let cut_off = crate::engine::AssistantReply { incomplete: true, ..reply.clone() };
        let mut cut_actions = Vec::new();
        let cut_out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_assistant_reply_card(ui, &p, &view, &cut_off, &mut cut_actions);
            });
        });
        let mut cut_texts = Vec::new();
        for c in &cut_out.shapes {
            collect(&c.shape, &mut cut_texts);
        }
        assert!(cut_texts.iter().any(|t| t == "Stopped early. This answer is incomplete."), "{cut_texts:?}");
        let mut cloud = settings.clone();
        cloud.assistant_capture_full_screen = true;
        cloud.assistant_provider = PromptProvider::Gemini;
        cloud.assistant_live_mode = true;
        cloud.cloud_enabled = true;
        let cloud_view = UiView { settings: &cloud, ..view };
        let notice = screen_capture_notice(&cloud_view);
        assert!(notice.contains("Full monitor - Gemini Live") && notice.contains("Charges may apply"));
        assert!(notice.contains("your voice only when you finish"));
        assert!(!notice.contains("ElevenLabs"));
        let mut external = cloud.clone();
        external.assistant_speak_reply = true;
        external.assistant_use_elevenlabs = true;
        let speech_view = UiView { settings: &external, elevenlabs_key_present: true, ..cloud_view };
        assert!(screen_capture_notice(&speech_view).contains("If Live fails, ElevenLabs"));
        let local_voice = UiView { elevenlabs_key_present: false, ..speech_view };
        assert!(!screen_capture_notice(&local_voice).contains("ElevenLabs"));
        let mut standard = cloud.clone();
        standard.assistant_live_mode = false;
        let regular = screen_capture_notice(&UiView { settings: &standard, ..cloud_view });
        assert!(regular.contains("question text") && !regular.contains("microphone audio"));
        let missing = UiView { api_keys_present: (false, false, false), ..cloud_view };
        assert!(screen_capture_notice(&missing).contains("Missing GEMINI_API_KEY"));
    }

    fn collect_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_shape_texts(s, out)),
            _ => {}
        }
    }

    fn assert_no_tofu_glyphs(joined: &str, context: &str) {
        for forbidden in [
            '\u{2713}', '\u{2714}', '\u{25BE}', '\u{25B8}', '\u{2715}', '\u{2716}', '\u{2605}',
            '\u{2699}',
        ] {
            assert!(
                !joined.contains(forbidden),
                "{context}: found forbidden Unicode tofu glyph '{forbidden}' in:\n{joined}"
            );
        }
    }

    #[test]
    fn home_info_banner_priority_cascade_dismissal_and_restore_link() {
        assert_eq!(HOME_INFO_BANNERS.len(), 5);
        assert!(matches!(
            home_banner_cta_action("hub_banner_quiet_mic"),
            UiAction::MicQuizOpen
        ));
        assert!(matches!(
            home_banner_cta_action("hub_banner_mcp_cli"),
            UiAction::OpenSettingsSection(SettingsSection::Integrations)
        ));
        assert!(matches!(
            home_banner_cta_action("hub_banner_transforms"),
            UiAction::GoPage(Page::Transforms)
        ));
        assert!(matches!(
            home_banner_cta_action("hub_banner_mouse_controller"),
            UiAction::OpenHotkeyPicker
        ));
        assert!(matches!(
            home_banner_cta_action("hub_banner_spotlight_tour"),
            UiAction::TourStart
        ));

        let mut dismissed: Vec<String> = Vec::new();
        let mut idx = 0usize;

        // Priority cascade through all 5 cards in strict order
        for (expected_pos, expected) in HOME_INFO_BANNERS.iter().enumerate() {
            let (banner, cur_idx, total) =
                select_active_home_banner(&dismissed, &mut idx).expect("expected visible banner");
            assert_eq!(banner.id, expected.id, "priority step {expected_pos}");
            assert_eq!(cur_idx, 0);
            assert_eq!(total, HOME_INFO_BANNERS.len() - expected_pos);
            dismissed.push(banner.id.to_owned());
        }

        // Once all 5 are dismissed, carousel returns None and index resets to 0
        idx = 3;
        assert!(select_active_home_banner(&dismissed, &mut idx).is_none());
        assert_eq!(idx, 0);

        // Rendering Home with all banners dismissed shows subtle "Restore tips" link only then
        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 1,
            anchor: 0,
            engine: crate::engine::EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let file_import = crate::engine::FileImportSnapshot::default();
        let registry = TourRegistry::new();

        let render_home_text = |s: &crate::storage::Settings| -> String {
            registry.begin_frame();
            let view = UiView {
                page: Page::Dictate,
                settings: s,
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
                meeting_summarizing: false,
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
                tour_registry: &registry,
                checklist: &crate::ui::test_stores().checklist,
                mic_quiz: &crate::ui::test_stores().mic_quiz,
                stacked_in_flight: 0,
                deeplink_os_registered: false,
                feature_options_open: None,
                engine_popover_open: None,
            };
            let mut dictate_ui = DictateUiState::default();
            let mut show_how = false;
            let mut recent_open = false;
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_dictate(
                                ui,
                                &p,
                                &view,
                                &mut dictate_ui,
                                &mut show_how,
                                &mut recent_open,
                                &mut actions,
                            );
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect_shape_texts(&c.shape, &mut texts);
            }
            texts.join("\n")
        };

        let first_frame = render_home_text(&settings);
        assert!(first_frame.contains("Working around other people?"));
        assert!(first_frame.contains("Show me how"));
        assert!(!first_frame.contains("Restore tips"));
        assert_no_tofu_glyphs(&first_frame, "Home with banner #1");

        settings.dismissed_banners = dismissed;
        let all_dismissed = render_home_text(&settings);
        assert!(all_dismissed.contains("Restore tips"));
        assert!(!all_dismissed.contains("Working around other people?"));
        assert!(registry.rect_of("dictate.info_cards").is_some());
        assert_no_tofu_glyphs(&all_dismissed, "Home with all banners dismissed");
    }

    #[test]
    fn active_call_banner_and_local_ai_status_strip_cover_all_states() {
        let (ctx, p) = test_egui_ctx(ThemeId::Obsidian);
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 1,
            anchor: 0,
            engine: crate::engine::EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let file_import = crate::engine::FileImportSnapshot::default();
        let call = DetectedCall {
            app_name: "Zoom".into(),
            process_name: "zoom.exe".into(),
            pid: 4242,
            window_title: Some("Design Weekly".into()),
        };

        let make_view = |llm_status: &'static crate::local_llm::LocalLlmStatus,
                         installed: &'static std::collections::HashSet<String>,
                         active_call: Option<&'static DetectedCall>| {
            UiView {
                page: Page::Dictate,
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
                meeting_summarizing: false,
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
                local_llm_status: llm_status,
                installed_local_llm_ids: installed,
                vibe_stats: &crate::ui::test_stores().vibe_stats,
                active_call,
                tour_registry: &crate::ui::test_stores().tour_registry,
                checklist: &crate::ui::test_stores().checklist,
                mic_quiz: &crate::ui::test_stores().mic_quiz,
                stacked_in_flight: 0,
                deeplink_os_registered: false,
                feature_options_open: None,
                engine_popover_open: None,
            }
        };

        // 1. Not installed
        let not_installed_status = Box::leak(Box::new(crate::local_llm::LocalLlmStatus {
            runtime_installed: false,
            running: false,
            model_id: None,
            cpu_fallback: false,
            in_flight: 0,
            idle_unload_secs: 180,
            last_error: None,
        }));
        let empty_installed = Box::leak(Box::new(std::collections::HashSet::new()));
        let v1 = make_view(not_installed_status, empty_installed, None);
        assert_eq!(
            local_ai_strip_state(&v1),
            LocalAiStripState::NotInstalled {
                label: "Built-in AI not installed".into(),
            }
        );

        // 2. Ready (0 MB VRAM idle)
        let ready_status = Box::leak(Box::new(crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            running: false,
            model_id: None,
            cpu_fallback: false,
            in_flight: 0,
            idle_unload_secs: 180,
            last_error: None,
        }));
        let mut installed_set = std::collections::HashSet::new();
        installed_set.insert("qwen2.5-1.5b".to_owned());
        let installed_ref = Box::leak(Box::new(installed_set));
        let v2 = make_view(ready_status, installed_ref, None);
        assert!(matches!(
            local_ai_strip_state(&v2),
            LocalAiStripState::ReadyIdle { ref label, .. } if label == "Local AI: Ready (0 MB VRAM idle)"
        ));

        // 3. Loaded GPU (~1550 MB VRAM) + Active call banner render at 480x760 Compact width
        let loaded_status = Box::leak(Box::new(crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            running: true,
            model_id: Some("qwen2.5-1.5b".into()),
            cpu_fallback: false,
            in_flight: 0,
            idle_unload_secs: 180,
            last_error: None,
        }));
        let call_ref = Box::leak(Box::new(call));
        let v3 = make_view(loaded_status, installed_ref, Some(call_ref));
        assert_eq!(
            local_ai_strip_state(&v3),
            LocalAiStripState::LoadedGpu {
                label: "Local AI: Loaded (~1550 MB VRAM)".into(),
                can_unload: true,
                idle_unload_secs: 180,
            }
        );

        let mut dictate_ui = DictateUiState::default();
        let mut show_how = false;
        let mut recent_open = false;
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_dictate(
                            ui,
                            &p,
                            &v3,
                            &mut dictate_ui,
                            &mut show_how,
                            &mut recent_open,
                            &mut actions,
                        );
                    });
                });
            },
        );
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect_shape_texts(&c.shape, &mut texts);
        }
        let joined = texts.join("\n");
        assert!(joined.contains("Active call detected in Zoom — Start bot-free recording?"));
        assert!(joined.contains("Record meeting"));
        assert!(joined.contains("Snooze 30m"));
        assert!(joined.contains("Local AI: Loaded (~1550 MB VRAM)"));
        assert!(joined.contains("Unload GPU"));
        assert_no_tofu_glyphs(&joined, "Active call + Local AI strip");

        // 4. Ollama ready & offline-installed states respect LocalAiBackend preference
        let ollama_models = Box::leak(Box::new(vec![
            "qwen3.5:4b".to_owned(),
            "llama3.2:latest".to_owned(),
        ]));
        let settings_ollama = Box::leak(Box::new(crate::storage::Settings {
            local_model: "qwen3.5:4b".into(),
            local_ai_backend: crate::storage::LocalAiBackend::Ollama,
            ..crate::storage::Settings::default()
        }));
        let mut v4 = make_view(ready_status, installed_ref, None);
        v4.settings = settings_ollama;
        v4.models = ollama_models;
        v4.ollama_available = true;
        assert_eq!(
            local_ai_strip_state(&v4),
            LocalAiStripState::OllamaReady {
                label: "Ollama: Ready".into(),
                model_name: Some("qwen3.5:4b".into()),
            }
        );

        v4.ollama_available = false;
        assert_eq!(
            local_ai_strip_state(&v4),
            LocalAiStripState::OllamaOfflineInstalled {
                label: "Ollama offline · 2 installed".into(),
            }
        );

        let empty_models: Vec<String> = Vec::new();
        let empty_ref: &'static [String] = Box::leak(Box::new(empty_models));
        v4.models = empty_ref;
        assert_eq!(
            local_ai_strip_state(&v4),
            LocalAiStripState::OllamaOfflineInstalled {
                label: "Ollama offline · no local models".into(),
            }
        );
        v4.ollama_available = true;
        assert_eq!(
            local_ai_strip_state(&v4),
            LocalAiStripState::OllamaOfflineInstalled {
                label: "Ollama: no models installed".into(),
            }
        );
    }

    #[test]
    fn local_ai_strip_and_hero_reject_missing_or_empty_ollama_model_and_align_auto() {
        let (_ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let ready_status = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            running: false,
            model_id: None,
            cpu_fallback: false,
            in_flight: 0,
            idle_unload_secs: 180,
            last_error: None,
        };
        let mut installed_builtin = std::collections::HashSet::new();
        installed_builtin.insert("qwen2.5-1.5b".to_owned());
        let installed_ollama = vec!["llama3.2:latest".to_owned()];

        // 1. Ollama online with models, but settings.local_model is missing or empty:
        //    never fall back to models.first() / OllamaReady, and hero never says "ready, local AI" or "ready, speech + AI".
        for bad_model in ["missing:latest", ""] {
            let settings_clean_on = crate::storage::Settings {
                cleanup: true,
                cloud_enabled: false,
                local_ai_backend: crate::storage::LocalAiBackend::Ollama,
                local_model: bad_model.into(),
                ..crate::storage::Settings::default()
            };
            let view_on = UiView {
                models: &installed_ollama,
                ollama_available: true,
                local_llm_status: &ready_status,
                installed_local_llm_ids: &installed_builtin,
                ..crate::ui::make_test_view(Page::Dictate, &settings_clean_on)
            };
            let strip_on = local_ai_strip_state(&view_on);
            assert!(
                matches!(strip_on, LocalAiStripState::NotInstalled { .. }),
                "bad_model={bad_model:?} must yield NotInstalled, got {strip_on:?}"
            );
            assert_eq!(hero_ready_status(&p, &view_on).0, "ready, AI off");

            let settings_clean_hotkey = crate::storage::Settings {
                cleanup: false,
                cloud_enabled: false,
                clean_hotkey: Some("ctrl+shift+f8".into()),
                local_ai_backend: crate::storage::LocalAiBackend::Ollama,
                local_model: bad_model.into(),
                ..crate::storage::Settings::default()
            };
            let view_hk = UiView {
                models: &installed_ollama,
                ollama_available: true,
                local_llm_status: &ready_status,
                installed_local_llm_ids: &installed_builtin,
                ..crate::ui::make_test_view(Page::Dictate, &settings_clean_hotkey)
            };
            let strip_hk = local_ai_strip_state(&view_hk);
            assert!(
                matches!(strip_hk, LocalAiStripState::NotInstalled { .. }),
                "bad_model={bad_model:?} with clean_hotkey must yield NotInstalled, got {strip_hk:?}"
            );
            assert_eq!(hero_ready_status(&p, &view_hk).0, "ready, local speech");
        }

        // 2. LocalAiBackend::Auto with missing selected Built-in (qwen3-4b selected, qwen2.5-1.5b installed)
        //    and valid online Ollama model ("llama3.2:latest") routes to OllamaReady.
        let settings_auto = crate::storage::Settings {
            cleanup: true,
            cloud_enabled: false,
            local_ai_backend: crate::storage::LocalAiBackend::Auto,
            local_ai_model_id: "qwen3-4b".into(),
            local_model: "llama3.2:latest".into(),
            ..crate::storage::Settings::default()
        };
        let view_auto = UiView {
            models: &installed_ollama,
            ollama_available: true,
            local_llm_status: &ready_status,
            installed_local_llm_ids: &installed_builtin,
            ..crate::ui::make_test_view(Page::Dictate, &settings_auto)
        };
        assert_eq!(
            local_ai_strip_state(&view_auto),
            LocalAiStripState::OllamaReady {
                label: "Ollama: Ready".into(),
                model_name: Some("llama3.2:latest".into()),
            }
        );
        assert_eq!(hero_ready_status(&p, &view_auto).0, "ready, local AI");
    }

    #[test]
    fn mic_quiz_modal_renders_all_three_steps_cleanly_at_compact_and_wide() {
        assert_eq!(mic_quiz_step_index(MicQuizStep::NoiseFloor), 0);
        assert_eq!(mic_quiz_step_index(MicQuizStep::WhisperTest), 1);
        assert_eq!(mic_quiz_step_index(MicQuizStep::Recommendations), 2);
        assert!(mic_quiz_rms_bar_fraction(0.0) == 0.0);
        assert!(mic_quiz_rms_bar_fraction(0.015) > 0.3);
        assert!(mic_quiz_rms_bar_fraction(1.0) == 1.0);

        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 1,
            anchor: 0,
            engine: crate::engine::EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let mut levels = VecDeque::new();
        levels.push_back(0.018);
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let file_import = crate::engine::FileImportSnapshot::default();
        let mics = vec!["USB Studio Mic".to_owned(), "Headset Mic".to_owned()];

        let run_step = |quiz: &MicQuizState, width: f32| -> String {
            let (ctx, p) = test_egui_ctx(ThemeId::Paper);
            let view = UiView {
                page: Page::Dictate,
                settings: &settings,
                snap: &snap,
                levels: &levels,
                history: &[],
                history_stats: &history_stats,
                favorites: &[],
                vocab_suggestions: &[],
                models: &[],
                ollama_available: true,
                mics: &mics,
                model_status: &model_status,
                update_status: &update_status,
                api_keys_present: (false, false, false),
                elevenlabs_key_present: false,
                hotkey_display: "Mouse Back",
                hotkey_parts: &[],
                demo_recording: false,
                demo_score_tooltip: false,
                retained: &[],
                clipboard_recovery: false,
                assistant_reply: None,
                assistant_speaking: false,
                meeting_active: false,
                meeting_summarizing: false,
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
                mic_quiz: quiz,
                stacked_in_flight: 0,
                deeplink_os_registered: false,
                feature_options_open: None,
                engine_popover_open: None,
            };
            let mut actions = Vec::new();
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                ..Default::default()
            };
            // Frame 0 measures the centered Area; Frame 1 paints it visibly.
            let _ = ctx.run(raw.clone(), |ctx| {
                render_mic_quiz_modal(ctx, &p, &view, &mut actions);
            });
            let out = ctx.run(raw, |ctx| {
                render_mic_quiz_modal(ctx, &p, &view, &mut actions);
            });
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect_shape_texts(&c.shape, &mut texts);
            }
            texts.join("\n")
        };

        // Step 1: NoiseFloor
        let mut quiz = MicQuizState::default();
        quiz.open_with_mic("USB Studio Mic".into());
        quiz.error = Some("Sample mic error".into());
        let step1_text = run_step(&quiz, 480.0);
        assert!(step1_text.contains("Step 1 of 3"));
        assert!(step1_text.contains("Measure room noise (2s)"));
        assert!(step1_text.contains("Sample mic error"));
        assert_eq!(step1_text.matches("Mic & Quiet-Room Calibration").count(), 1);
        assert_no_tofu_glyphs(&step1_text, "Mic Quiz Step 1");

        // Step 2: WhisperTest (verifies non-hotkey copy + peak readout)
        quiz.begin_noise_floor();
        assert!(quiz.error.is_none());
        quiz.push_rms_sample(0.003, 2.1);
        assert_eq!(quiz.step, MicQuizStep::WhisperTest);
        quiz.begin_whisper_test();
        quiz.push_rms_sample(0.022, 0.5);
        let step2_text = run_step(&quiz, 480.0);
        assert!(step2_text.contains("Step 2 of 3"));
        assert!(step2_text.contains("Speak softly into your chosen microphone"));
        assert!(step2_text.contains("Finish & see recommendation"));
        assert_no_tofu_glyphs(&step2_text, "Mic Quiz Step 2");

        // Step 3: Recommendations
        quiz.finish_whisper_test();
        assert_eq!(quiz.step, MicQuizStep::Recommendations);
        assert!(quiz.recommended_quiet_mode);
        let step3_text = run_step(&quiz, 960.0);
        assert!(step3_text.contains("Step 3 of 3"));
        assert!(step3_text.contains("Quiet Mode: ON"));
        assert!(step3_text.contains("USB Studio Mic"));
        assert!(step3_text.contains("Apply recommended setup"));
        assert!(step3_text.contains("Close"));
        assert_no_tofu_glyphs(&step3_text, "Mic Quiz Step 3");
    }

    #[test]
    fn tour_registry_tracks_home_and_lab_anchors() {
        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 1,
            anchor: 0,
            engine: crate::engine::EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let file_import = crate::engine::FileImportSnapshot::default();
        let registry = TourRegistry::new();

        let view = UiView {
            page: Page::Dictate,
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
            meeting_summarizing: false,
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
            tour_registry: &registry,
            checklist: &crate::ui::test_stores().checklist,
            mic_quiz: &crate::ui::test_stores().mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
            feature_options_open: None,
            engine_popover_open: None,
        };

        // Home anchors (both wide and Compact, drawers closed and open)
        for drawer in [HomeDrawer::None, HomeDrawer::VoiceTest, HomeDrawer::AudioFile] {
            for width in [960.0_f32, 480.0_f32] {
                registry.begin_frame();
                let mut dictate_ui = DictateUiState {
                    active_drawer: drawer,
                    ..Default::default()
                };
                let mut show_how = false;
                let mut recent_open = false;
                let mut actions = Vec::new();
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                render_dictate(
                                    ui,
                                    &p,
                                    &view,
                                    &mut dictate_ui,
                                    &mut show_how,
                                    &mut recent_open,
                                    &mut actions,
                                );
                            });
                        });
                    },
                );
                for id in [
                    "dictate.puck",
                    "dictate.info_cards",
                    "dictate.sandbox",
                    "dictate.quiet",
                    "dictate.audio_drop",
                ] {
                    assert!(
                        registry.rect_of(id).is_some(),
                        "Home width {width}, drawer {drawer:?}: expected TourRegistry anchor '{id}'"
                    );
                }
            }
        }

        // Prompt Lab anchors (Desk inline, Sidebar pinned footer, Compact pinned footer)
        for (pinned, width, with_sidebar) in [
            (false, 960.0_f32, false),
            (true, 920.0_f32, true),
            (true, 480.0_f32, false),
        ] {
            registry.begin_frame();
            let mut lab_state = LabUiState {
                draft: "Draft a crisp release checklist.".into(),
                ..Default::default()
            };
            let mut actions = Vec::new();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    if with_sidebar {
                        egui::SidePanel::left("test_lab_sidebar")
                            .exact_width(216.0)
                            .show(ctx, |_ui| {});
                    }
                    if pinned {
                        egui::TopBottomPanel::bottom("test_lab_footer").show(ctx, |ui| {
                            render_lab_compact_footer(ui, &p, &view, &mut lab_state, &mut actions);
                        });
                    }
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_lab_with_footer_mode(
                            ui,
                            &p,
                            &view,
                            &mut lab_state,
                            pinned,
                            &mut actions,
                        );
                    });
                },
            );
            for id in ["lab.models", "lab.project", "lab.draft", "lab.editor", "lab.engineer", "lab.more"] {
                assert!(
                    registry.rect_of(id).is_some(),
                    "Prompt Lab pinned={pinned} width={width} sidebar={with_sidebar}: expected TourRegistry anchor '{id}'"
                );
            }
        }
    }

    #[test]
    fn dictation_only_home_streamlines_cards_shows_mic_test_and_eight_recents() {
        let (ctx, p) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let settings = crate::storage::Settings {
            dictation_only: true,
            ..Default::default()
        };
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 1,
            anchor: 0,
            engine: crate::engine::EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let file_import = crate::engine::FileImportSnapshot::default();
        let registry = TourRegistry::new();
        let call = DetectedCall {
            app_name: "Zoom".into(),
            process_name: "Zoom.exe".into(),
            pid: 42,
            window_title: Some("Team Standup".into()),
        };
        let reply = crate::engine::AssistantReply {
            turn: 0,
            question: "Summarize this".into(),
            answer: "Hidden reply".into(),
            app_name: Some("Code".into()),
            scope_label: "Active window".into(),
            provider_label: "Local".into(),
            tts_note: None,
            error: None,
            streaming: false,
            incomplete: false,
        };
        let history: Vec<crate::storage::HistoryEntry> = (1..=10)
            .map(|i| crate::storage::HistoryEntry {
                when: format!("2026-12-02T12:{i:02}:00"),
                unix: 1_700_000_000 + i as u64,
                raw: format!("Dictation item #{i}"),
                cleaned: format!("Dictation item #{i}"),
                seconds: 2.0,
                processing_secs: 0.2,
                engine: "Parakeet".into(),
                outcome: "pasted".into(),
                app_name: "Notepad".into(),
                app_icon: None,
                kind: String::new(),
                fixes: Default::default(),
            })
            .collect();

        let view = UiView {
            page: Page::Dictate,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &history,
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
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
            assistant_reply: Some(&reply),
            assistant_speaking: false,
            meeting_active: false,
            meeting_summarizing: false,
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
            active_call: Some(&call),
            tour_registry: &registry,
            checklist: &crate::ui::test_stores().checklist,
            mic_quiz: &crate::ui::test_stores().mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
            feature_options_open: None,
            engine_popover_open: None,
        };

        for (width, height) in [(920.0_f32, 720.0_f32), (480.0_f32, 760.0_f32)] {
            // Viewport check at exact 920x720 / 480x760 for horizontal overflow & above-fold controls
            let mut dictate_ui = DictateUiState::default();
            let mut show_how = false;
            let mut recent_open = true;
            let mut actions = Vec::new();
            let mut out = egui::FullOutput::default();
            for _ in 0..2 {
                actions.clear();
                out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, height))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                render_dictate(
                                    ui,
                                    &p,
                                    &view,
                                    &mut dictate_ui,
                                    &mut show_how,
                                    &mut recent_open,
                                    &mut actions,
                                );
                            });
                        });
                    },
                );
            }
            let mut viewport_items = Vec::new();
            for c in &out.shapes {
                collect_text_rects(&c.shape, &mut viewport_items);
            }
            let overflowing: Vec<_> = viewport_items
                .iter()
                .filter(|(_, r)| r.right() > width + 1.0)
                .map(|(t, r)| format!("{t:?}@{:.1}..{:.1}", r.left(), r.right()))
                .collect();
            assert!(
                overflowing.is_empty(),
                "Dictation Only Home ({width}x{height}) overflowed width {width}: {overflowing:?}"
            );

            // Full-content pass (tall height at exact width) to inspect all 8 scrollable recent items
            let mut full_out = egui::FullOutput::default();
            for _ in 0..2 {
                actions.clear();
                full_out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 2000.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                render_dictate(
                                    ui,
                                    &p,
                                    &view,
                                    &mut dictate_ui,
                                    &mut show_how,
                                    &mut recent_open,
                                    &mut actions,
                                );
                            });
                        });
                    },
                );
            }
            let mut items = Vec::new();
            for c in &full_out.shapes {
                collect_text_rects(&c.shape, &mut items);
            }
            let joined: String = items.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert_no_tofu_glyphs(&joined, &format!("Dictation Only Home {width}x{height}"));

            // Hidden Full-Workspace surfaces
            for hidden in [
                "Ask screen",
                "Active call detected",
                "Screen Assistant",
                "Suggested vocabulary",
                "Dictionary & snippets",
                "Send to Lab",
                "Send to Rewrite",
                "Save to Meetings",
                "Save to Scratchpad",
                "Tip 1 of",
                "Restore tips",
                "All history",
            ] {
                assert!(
                    !joined.contains(hidden),
                    "Dictation Only Home ({width}x{height}) must hide '{hidden}'"
                );
            }

            // Visible streamlined surfaces (drawers collapsed by default behind hero rail triggers)
            assert!(joined.contains("Calibrate mic"), "Expected Calibrate mic button at {width}x{height}");
            assert!(joined.contains("Voice test"), "Expected Voice test drawer trigger at {width}x{height}");
            assert!(
                joined.contains("Audio file"),
                "Dictation Only Home ({width}x{height}) must show Audio file drawer trigger"
            );
            assert!(
                !joined.contains("To Writing"),
                "Dictation Only Home ({width}x{height}) must hide To Writing button"
            );
            assert!(joined.contains("8 shown"), "Expected '8 shown' badge at {width}x{height}");
            for i in 3..=10 {
                assert!(
                    joined.contains(&format!("Dictation item #{i}")),
                    "Expected recent item #{i} at {width}x{height}"
                );
            }
            assert!(
                items.iter().all(|(t, _)| t != "Dictation item #2" && t != "Dictation item #1"),
                "Only 8 most recent dictations should be rendered in Dictation Only"
            );
            assert!(
                items.iter().filter(|(t, _)| t == "Copy").count() >= 8,
                "Expected Copy buttons for all 8 recent items at {width}x{height}"
            );

            // Check zero horizontal overflow beyond screen width across full content
            for (txt, rect) in &items {
                assert!(
                    rect.right() <= width + 1.0,
                    "Dictation Only Home ({width}x{height}) overflow on '{txt}': right={} > {width}",
                    rect.right()
                );
            }
        }

        // Clicking Calibrate mic emits UiAction::MicQuizOpen
        let mut dictate_ui = DictateUiState::default();
        let mut show_how = false;
        let mut recent_open = true;
        let mut actions = Vec::new();
        let mut click_lookup_out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            click_lookup_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 720.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("dictate_home_click")
                            .vertical_scroll_offset(0.0)
                            .show(ui, |ui| {
                                render_dictate(
                                    ui,
                                    &p,
                                    &view,
                                    &mut dictate_ui,
                                    &mut show_how,
                                    &mut recent_open,
                                    &mut actions,
                                );
                            });
                    });
                },
            );
        }
        let mut click_items = Vec::new();
        for c in &click_lookup_out.shapes {
            collect_text_rects(&c.shape, &mut click_items);
        }
        let pos = click_items
            .iter()
            .find(|(t, _)| t == "Calibrate mic")
            .map(|(_, r)| r.center())
            .expect("Calibrate mic rect must exist");
        for pressed in [true, false] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 720.0))),
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("dictate_home_click")
                            .vertical_scroll_offset(0.0)
                            .show(ui, |ui| {
                                render_dictate(
                                    ui,
                                    &p,
                                    &view,
                                    &mut dictate_ui,
                                    &mut show_how,
                                    &mut recent_open,
                                    &mut actions,
                                );
                            });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::MicQuizOpen)),
            "Clicking Calibrate mic must emit UiAction::MicQuizOpen, got {actions:?}"
        );
    }

    fn collect_text_rects(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let bounds = if t.galley.mesh_bounds.is_positive() {
                    t.galley.mesh_bounds
                } else {
                    t.galley.rect
                };
                out.push((
                    t.galley.text().to_owned(),
                    bounds.translate(t.pos.to_vec2()),
                ));
            }
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_text_rects(s, out)),
            _ => {}
        }
    }

    #[test]
    fn models_popover_controls_never_overlap_across_widths() {
        struct LabViewFixture {
            snap: crate::app::Snap,
            levels: std::collections::VecDeque<f32>,
            history_stats: crate::ui::HistoryStatsView,
            model_status: crate::ui::ModelStatusSnapshot,
            update_status: crate::updater::UpdateSnapshot,
            file_import: crate::engine::FileImportSnapshot,
            favorites: Vec<crate::storage::Favorite>,
            retained: Vec<(String, String)>,
        }

        impl LabViewFixture {
            fn new() -> Self {
                Self {
                    snap: crate::app::Snap {
                        phase: Phase::Idle,
                        started: None,
                        generation: 0,
                        anchor: 0,
                        engine: EngineState::Ready("Parakeet".into()),
                        status: String::new(),
                        live_text: String::new(),
                        live_note: String::new(),
                        recording_error: String::new(),
                        outcome: None,
                    },
                    levels: std::collections::VecDeque::new(),
                    history_stats: crate::ui::HistoryStatsView::default(),
                    model_status: crate::ui::ModelStatusSnapshot::default(),
                    update_status: crate::updater::UpdateSnapshot::default(),
                    file_import: crate::engine::FileImportSnapshot::default(),
                    favorites: vec![crate::storage::Favorite {
                        name: "Bug triage".into(),
                        text: "Investigate root cause and write regression test.".into(),
                        when: "12:00".into(),
                        uses: 2,
                    }],
                    retained: vec![("v2".into(), "Retained draft content".into())],
                }
            }

            fn view<'a>(
                &'a self,
                settings: &'a crate::storage::Settings,
                local_models: &'a [String],
                ollama_available: bool,
                api_keys_present: (bool, bool, bool),
            ) -> UiView<'a> {
                UiView {
                    page: Page::Lab,
                    settings,
                    snap: &self.snap,
                    levels: &self.levels,
                    history: &[],
                    history_stats: &self.history_stats,
                    favorites: &self.favorites,
                    vocab_suggestions: &[],
                    models: local_models,
                    ollama_available,
                    mics: &[],
                    model_status: &self.model_status,
                    update_status: &self.update_status,
                    api_keys_present,
                    elevenlabs_key_present: false,
                    hotkey_display: "Ctrl + Space",
                    hotkey_parts: &[],
                    demo_recording: false,
                    demo_score_tooltip: false,
                    retained: &self.retained,
                    clipboard_recovery: false,
                    assistant_reply: None,
                    assistant_speaking: false,
                    meeting_active: false,
                    meeting_summarizing: false,
                    file_import: &self.file_import,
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
                    feature_options_open: None,
                    engine_popover_open: None,
                }
            }
        }

        fn assert_painted_texts_clean(
            out: &egui::FullOutput,
            width: f32,
            label: &str,
        ) -> Vec<(String, Rect)> {
            let mut texts = Vec::new();
            for clipped in &out.shapes {
                collect_text_rects(&clipped.shape, &mut texts);
            }
            assert!(!texts.is_empty(), "{label}: expected painted text shapes");
            for (txt, rect) in &texts {
                assert!(
                    rect.left() >= -0.5 && rect.right() <= width + 1.0,
                    "{label}: `{txt}` ({rect:?}) overflowed viewport width {width}"
                );
            }
            for i in 0..texts.len() {
                for j in (i + 1)..texts.len() {
                    let (a_txt, a_rect) = &texts[i];
                    let (b_txt, b_rect) = &texts[j];
                    let overlap = a_rect.intersect(*b_rect);
                    assert!(
                        !overlap.is_positive(),
                        "{label}: `{a_txt}` ({a_rect:?}) overlapped `{b_txt}` ({b_rect:?})"
                    );
                }
            }
            texts
        }

        let fx = LabViewFixture::new();
        let populated_models = vec!["qwen3:8b".to_owned(), "llama3.1:8b".to_owned()];
        let empty_models: Vec<String> = Vec::new();

        let cloud_settings = crate::storage::Settings {
            prompt_engine: PromptProvider::OpenAi,
            openai_model: "gpt-5-mini".into(),
            prompt_judge: PromptProvider::Gemini,
            gemini_model: "gemini-3.8-flash".into(),
            cloud_enabled: true,
            ..Default::default()
        };
        let missing_key_settings = crate::storage::Settings {
            prompt_engine: PromptProvider::Anthropic,
            claude_model: "claude-sonnet-4-6".into(),
            prompt_judge: PromptProvider::Gemini,
            gemini_model: "gemini-3.8-flash".into(),
            cloud_enabled: true,
            ..Default::default()
        };
        let offline_local_settings = crate::storage::Settings {
            prompt_engine: PromptProvider::Local,
            engine_local_model: "qwen3:8b".into(),
            prompt_judge: PromptProvider::Gemini,
            gemini_model: "gemini-3.8-flash".into(),
            cloud_enabled: false,
            ..Default::default()
        };

        // 1. Verify zero painted text overlap & zero horizontal overflow across dark, light,
        //    HighContrast themes and every responsive breakpoint (including wide_header && !two_col
        //    at 565 px, two_col boundary at 628 px, Compact 480 px, and zoomed Compact 320 px).
        for theme in [
            ThemeId::CadSlate,
            ThemeId::BlueprintPaper,
            ThemeId::Paper,
            ThemeId::HighContrast,
        ] {
            for (cfg_name, settings, models_slice, ollama_ok, keys) in [
                ("cloud", &cloud_settings, populated_models.as_slice(), true, (true, true, true)),
                ("missing_key", &missing_key_settings, populated_models.as_slice(), true, (false, false, false)),
                ("offline_local", &offline_local_settings, empty_models.as_slice(), false, (false, false, false)),
            ] {
                for width in [920.0_f32, 790.0, 628.0, 565.0, 480.0, 320.0] {
                    let (ctx, p) = test_egui_ctx(theme);
                    let view = fx.view(settings, models_slice, ollama_ok, keys);
                    let mut state = LabUiState {
                        show_models_popover: true,
                        ..Default::default()
                    };
                    let mut actions = Vec::new();
                    let mut out = egui::FullOutput::default();

                    for _ in 0..2 {
                        actions.clear();
                        out = ctx.run(
                            egui::RawInput {
                                screen_rect: Some(Rect::from_min_size(
                                    pos2(0.0, 0.0),
                                    vec2(width, 760.0),
                                )),
                                ..Default::default()
                            },
                            |ctx| {
                                egui::CentralPanel::default().show(ctx, |ui| {
                                    render_models_popover(
                                        ui,
                                        &p,
                                        &view,
                                        &mut state,
                                        false,
                                        &mut actions,
                                    );
                                });
                            },
                        );
                    }

                    let texts = assert_painted_texts_clean(
                        &out,
                        width,
                        &format!("{theme:?}/{cfg_name} w={width}"),
                    );
                    if cfg_name == "missing_key" {
                        assert!(
                            texts.iter().any(|(t, _)| t.contains("ANTHROPIC_API_KEY")),
                            "{theme:?} w={width}: expected ANTHROPIC_API_KEY warning"
                        );
                    }
                    if cfg_name == "offline_local" {
                        assert!(
                            texts.iter().any(|(t, _)| t == "qwen3:8b"),
                            "{theme:?} w={width}: configured local model should stay visible when Ollama is offline"
                        );
                    }
                }
            }
        }

        // 2. Verify Target segment click, busy=true click suppression, and More settings… click.
        let (ctx, p) = test_egui_ctx(ThemeId::CadSlate);
        let view = fx.view(&cloud_settings, &populated_models, true, (true, true, true));
        let mut state = LabUiState {
            show_models_popover: true,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_models_popover(ui, &p, &view, &mut state, false, &mut actions);
                    });
                },
            );
        }
        let texts = assert_painted_texts_clean(&out, 920.0, "interaction_probe");
        let coding_pos = texts
            .iter()
            .find(|(t, _)| t == "Coding")
            .map(|(_, r)| r.center())
            .expect("Coding segment painted rect");
        let more_pos = texts
            .iter()
            .find(|(t, _)| t == "Prompt Lab Options...")
            .map(|(_, r)| r.center())
            .expect("Prompt Lab Options... painted rect");

        actions.clear();
        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                    events: vec![
                        egui::Event::PointerMoved(coding_pos),
                        egui::Event::PointerButton {
                            pos: coding_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_models_popover(ui, &p, &view, &mut state, true, &mut actions);
                    });
                },
            );
        }
        assert!(
            !actions.iter().any(|a| matches!(a, UiAction::SetPromptTarget(_))),
            "Clicking Coding while busy=true must not emit SetPromptTarget, got {actions:?}"
        );

        actions.clear();
        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                    events: vec![
                        egui::Event::PointerMoved(coding_pos),
                        egui::Event::PointerButton {
                            pos: coding_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_models_popover(ui, &p, &view, &mut state, false, &mut actions);
                    });
                },
            );
        }
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, UiAction::SetPromptTarget(PromptTarget::ClaudeCode))),
            "Clicking Coding segment must emit SetPromptTarget(ClaudeCode), got {actions:?}"
        );

        actions.clear();
        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                    events: vec![
                        egui::Event::PointerMoved(more_pos),
                        egui::Event::PointerButton {
                            pos: more_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_models_popover(ui, &p, &view, &mut state, false, &mut actions);
                    });
                },
            );
        }
        assert!(!state.show_models_popover, "Prompt Lab Options... must close popover");
        assert!(
            actions.iter().any(|a| matches!(
                a,
                UiAction::OpenFeatureOptions {
                    window: crate::ui::FeatureWindow::PromptLab,
                    ..
                }
            )),
            "Clicking Prompt Lab Options... must emit OpenFeatureOptions(PromptLab), got {actions:?}"
        );

        // 3. Non-vacuous header clamping test at both Compact (480 px) and Sidebar single-row (556 px).
        for (layout, width) in [
            (crate::theme::LayoutId::Compact, 480.0_f32),
            (crate::theme::LayoutId::Sidebar, 556.0_f32),
        ] {
            let long_settings = crate::storage::Settings {
                layout,
                openai_model: "very-long-experimental-model-name-2026-preview-edition".into(),
                ..cloud_settings.clone()
            };
            let long_view = fx.view(&long_settings, &populated_models, true, (true, true, true));
            let (ctx_hdr, p_hdr) = test_egui_ctx(ThemeId::CadSlate);
            let mut hdr_state = LabUiState::default();
            let mut hdr_actions = Vec::new();
            let mut hdr_out = egui::FullOutput::default();
            for _ in 0..2 {
                hdr_out = ctx_hdr.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_lab_header(
                                ui,
                                &p_hdr,
                                &long_view,
                                &mut hdr_state,
                                false,
                                &mut hdr_actions,
                            );
                        });
                    },
                );
            }
            let hdr_texts = assert_painted_texts_clean(
                &hdr_out,
                width,
                &format!("header {layout:?} w={width}"),
            );
            assert!(
                hdr_texts.iter().any(|(t, _)| t == "New draft"),
                "Expected New draft in header at {width}"
            );
            assert!(
                hdr_texts.iter().any(|(t, _)| t.starts_with("Models")),
                "Expected clamped Models button in header at {width}"
            );
            assert!(
                hdr_texts.iter().all(|(t, _)| t != "Prompt Lab"),
                "Duplicate Prompt Lab title must not render inside header at {width}"
            );
        }

        // 4. Refactored undo and status/recovery banners stay clean and non-overlapping at 480 px & 320 px.
        let banner_view = fx.view(&cloud_settings, &populated_models, true, (true, true, true));
        for width in [480.0_f32, 320.0_f32] {
            let (ctx_b, p_b) = test_egui_ctx(ThemeId::CadSlate);
            let mut b_state = LabUiState {
                show_library: true,
                last_removed_favorite: Some((
                    0,
                    crate::storage::Favorite {
                        name: "Long favorite prompt template for cross-team bug triage".into(),
                        text: "Details".into(),
                        when: "12:00".into(),
                        uses: 1,
                    },
                )),
                status_note: "Pass kept v2 — rewrite scored lower (7.5 vs 8.0/10).".into(),
                status_kind: "dropped".into(),
                status_retained: true,
                ..Default::default()
            };
            let mut b_actions = Vec::new();
            let mut b_out = egui::FullOutput::default();
            for _ in 0..2 {
                b_out = ctx_b.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_favorites_panel(
                                ui,
                                &p_b,
                                &banner_view,
                                &mut b_state,
                                &mut b_actions,
                            );
                            ui.add_space(8.0);
                            render_lab_status_bars(
                                ui,
                                &p_b,
                                &banner_view,
                                &mut b_state,
                                false,
                                false,
                                false,
                                true,
                                &mut b_actions,
                            );
                        });
                    },
                );
            }
            let b_texts = assert_painted_texts_clean(&b_out, width, &format!("banners w={width}"));
            assert!(b_texts.iter().any(|(t, _)| t == "Undo"));
            assert!(b_texts.iter().any(|(t, _)| t == "Dismiss"));
            assert!(b_texts.iter().any(|(t, _)| t == "View recovery"));
        }

        // 5. Error banner shows "View recovery" only when retained items exist, works in Wide & Compact 480x760, and opens Recovery.
        let mut err_fx = LabViewFixture::new();
        err_fx.retained = vec![(
            "Step 1 rewritten prompt".into(),
            "Checking failed: Gemini hit a spending or quota limit (HTTP 429): Your project has exceeded its monthly spending cap. Your written draft was kept in recovery.".into(),
        )];
        let err_view = err_fx.view(&cloud_settings, &populated_models, true, (true, true, true));
        for width in [1040.0_f32, 480.0_f32] {
            let (ctx_e, p_e) = test_egui_ctx(ThemeId::ClassicBlueprint);
            let mut e_state = LabUiState {
                draft: "Original draft".into(),
                error: Some("Checking failed: Gemini hit a spending or quota limit (HTTP 429): Your project has exceeded its monthly spending cap. Your written draft was kept in recovery.".into()),
                ..Default::default()
            };
            let mut e_actions = Vec::new();
            let mut e_out = egui::FullOutput::default();
            for _ in 0..2 {
                e_out = ctx_e.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        let pinned = use_pinned_lab_footer(
                            if width < 680.0 {
                                crate::theme::LayoutId::Compact
                            } else {
                                crate::theme::LayoutId::Sidebar
                            },
                            width,
                        );
                        if pinned {
                            egui::TopBottomPanel::bottom("lab_err_test_footer")
                                .min_height(compact_footer_min_height(&e_state, &err_view))
                                .show(ctx, |ui| {
                                    render_lab_compact_footer(ui, &p_e, &err_view, &mut e_state, &mut e_actions);
                                });
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_lab_with_footer_mode(ui, &p_e, &err_view, &mut e_state, pinned, &mut e_actions);
                        });
                    },
                );
            }
            let e_texts = assert_painted_texts_clean(&e_out, width, &format!("error recovery w={width}"));
            assert!(
                e_texts.iter().any(|(t, _)| t.contains("Checking failed:")),
                "Expected error message at width={width}"
            );
            let rec_btn_pos = e_texts
                .iter()
                .find(|(t, _)| t == "View recovery")
                .map(|(_, rect)| rect.center())
                .expect("Expected View recovery button inside error banner");

            let _click_out = ctx_e.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                    events: vec![
                        egui::Event::PointerMoved(rec_btn_pos),
                        egui::Event::PointerButton {
                            pos: rec_btn_pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        },
                        egui::Event::PointerButton {
                            pos: rec_btn_pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    let pinned = use_pinned_lab_footer(
                        if width < 680.0 {
                            crate::theme::LayoutId::Compact
                        } else {
                            crate::theme::LayoutId::Sidebar
                        },
                        width,
                    );
                    if pinned {
                        egui::TopBottomPanel::bottom("lab_err_test_footer")
                            .min_height(compact_footer_min_height(&e_state, &err_view))
                            .show(ctx, |ui| {
                                render_lab_compact_footer(ui, &p_e, &err_view, &mut e_state, &mut e_actions);
                            });
                    }
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_lab_with_footer_mode(ui, &p_e, &err_view, &mut e_state, pinned, &mut e_actions);
                    });
                },
            );
            assert!(e_state.show_recovery, "Clicking View recovery must open recovery at width={width}");
            let mut open_out = egui::FullOutput::default();
            for _ in 0..2 {
                open_out = ctx_e.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        let pinned = use_pinned_lab_footer(
                            if width < 680.0 {
                                crate::theme::LayoutId::Compact
                            } else {
                                crate::theme::LayoutId::Sidebar
                            },
                            width,
                        );
                        if pinned {
                            egui::TopBottomPanel::bottom("lab_err_test_footer")
                                .min_height(compact_footer_min_height(&e_state, &err_view))
                                .show(ctx, |ui| {
                                    render_lab_compact_footer(ui, &p_e, &err_view, &mut e_state, &mut e_actions);
                                });
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_lab_with_footer_mode(ui, &p_e, &err_view, &mut e_state, pinned, &mut e_actions);
                        });
                    },
                );
            }
            let open_texts = if width >= 680.0 {
                assert_painted_texts_clean(&open_out, width, &format!("recovery open w={width}"))
            } else {
                // On Compact, `lab_compact_bottom_sheet` floats on `Order::Foreground` above `CentralPanel`.
                let mut texts = Vec::new();
                for clipped in &open_out.shapes {
                    collect_text_rects(&clipped.shape, &mut texts);
                }
                for (txt, rect) in &texts {
                    assert!(
                        rect.left() >= -0.5 && rect.right() <= width + 1.0,
                        "recovery open w={width}: `{txt}` ({rect:?}) overflowed viewport width {width}"
                    );
                }
                texts
            };
            assert!(open_texts.iter().any(|(t, _)| t == "Recovery"));
            assert!(open_texts.iter().any(|(t, _)| t == "Hide recovery"));
            assert!(open_texts.iter().any(|(t, _)| t == "Step 1 rewritten prompt"));
            if width < 680.0 {
                // Recovery bottom sheet actions must stay strictly above the error banner inside lab-compact-footer.
                let sheet_bottom = open_texts
                    .iter()
                    .filter(|(t, _)| t == "Copy" || t == "Dismiss" || t == "Step 1 rewritten prompt")
                    .map(|(_, r)| r.bottom())
                    .fold(0.0_f32, f32::max);
                let footer_err_top = open_texts
                    .iter()
                    .filter(|(t, _)| t == "Hide recovery")
                    .map(|(_, r)| r.top())
                    .fold(f32::MAX, f32::min);
                assert!(
                    sheet_bottom < footer_err_top,
                    "Compact recovery sheet bottom ({sheet_bottom}) overlapped footer error top ({footer_err_top})"
                );
            }
        }

        // Without retained items, View recovery must not appear on the error banner.
        err_fx.retained.clear();
        let empty_ret_view = err_fx.view(&cloud_settings, &populated_models, true, (true, true, true));
        let (ctx_no_ret, p_no_ret) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let mut no_ret_state = LabUiState {
            error: Some("Gemini timed out before responding. Your draft is still saved.".into()),
            ..Default::default()
        };
        let mut no_ret_actions = Vec::new();
        let mut no_ret_out = egui::FullOutput::default();
        for _ in 0..2 {
            no_ret_out = ctx_no_ret.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_lab_status_bars(
                            ui,
                            &p_no_ret,
                            &empty_ret_view,
                            &mut no_ret_state,
                            false,
                            false,
                            false,
                            true,
                            &mut no_ret_actions,
                        );
                    });
                },
            );
        }
        let no_ret_texts = assert_painted_texts_clean(&no_ret_out, 480.0, "error without retained");
        assert!(!no_ret_texts.iter().any(|(t, _)| t == "View recovery"));

        // 6. Project context strip + popover render cleanly at Desk (840 px) and Compact (480x760).
        let mut proj_fx = LabViewFixture::new();
        let mut proj_settings = cloud_settings.clone();
        proj_settings.lab_recent_folders = vec![r"C:\dev\recent-one".into()];
        proj_settings.vibe_coding_roots = vec![r"C:\dev\workspace-two".into()];
        let proj_models = vec!["qwen3:4b".to_owned()];

        for (width, layout) in [
            (840.0_f32, crate::theme::LayoutId::Sidebar),
            (480.0_f32, crate::theme::LayoutId::Compact),
        ] {
            let mut s = proj_settings.clone();
            s.layout = layout;
            let proj_view = proj_fx.view(&s, &proj_models, true, (false, false, false));
            let (ctx_p, p_p) = test_egui_ctx(ThemeId::ClassicBlueprint);

            // Unattached state
            let mut st_unattached = LabUiState {
                draft: "Improve router error messages".into(),
                ..Default::default()
            };
            let mut p_actions = Vec::new();
            let mut out = egui::FullOutput::default();
            for _ in 0..2 {
                out = ctx_p.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        let pinned = use_pinned_lab_footer(layout, width);
                        if pinned {
                            egui::TopBottomPanel::bottom("proj_unattached_footer")
                                .min_height(compact_footer_min_height(&st_unattached, &proj_view))
                                .show(ctx, |ui| {
                                    render_lab_compact_footer(ui, &p_p, &proj_view, &mut st_unattached, &mut p_actions);
                                });
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_lab_with_footer_mode(ui, &p_p, &proj_view, &mut st_unattached, pinned, &mut p_actions);
                        });
                    },
                );
            }
            let texts = assert_painted_texts_clean(&out, width, &format!("proj unattached w={width}"));
            assert!(texts.iter().any(|(t, _)| t == "Add project folder"));
            assert!(texts.iter().any(|(t, _)| t == "Refine"));

            // Toolbox pill renders cleanly alongside unattached & attached project bar at Compact and Desktop widths
            let mut st_tb = LabUiState {
                draft: "Run grill me on my plan".into(),
                toolbox_summary: Some("18 cmds".into()),
                ..Default::default()
            };
            let tb_h = if use_pinned_lab_footer(layout, width) {
                760.0
            } else {
                900.0
            };
            let mut out_tb = egui::FullOutput::default();
            for _ in 0..2 {
                out_tb = ctx_p.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, tb_h))),
                        ..Default::default()
                    },
                    |ctx| {
                        let pinned = use_pinned_lab_footer(layout, width);
                        if pinned {
                            egui::TopBottomPanel::bottom("tb_pill_footer")
                                .min_height(compact_footer_min_height(&st_tb, &proj_view))
                                .show(ctx, |ui| {
                                    render_lab_compact_footer(ui, &p_p, &proj_view, &mut st_tb, &mut p_actions);
                                });
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_lab_with_footer_mode(ui, &p_p, &proj_view, &mut st_tb, pinned, &mut p_actions);
                        });
                    },
                );
            }
            let tb_texts = assert_painted_texts_clean(&out_tb, width, &format!("toolbox pill w={width}"));
            assert!(tb_texts.iter().any(|(t, _)| t == "Toolbox: 18 cmds"));

            // Attached + popover open + preview expanded (including long dual-route label)
            let mut st_attached = LabUiState {
                draft: "Update route_prompt in src/router.rs".into(),
                project_folder: Some(r"C:\dev\my-rust-app".into()),
                show_project_popover: true,
                show_project_context_preview: true,
                project_preview: Some(crate::project_context::ProjectContextPreview {
                    project_name: "my-rust-app".into(),
                    stack_tags: vec!["Rust".into(), "egui".into()],
                    commands: vec!["cargo test".into()],
                    files_count: 42,
                    truncated: false,
                    is_code_project: true,
                    matched_files: vec!["src/router.rs".into()],
                    preview_body: "Project: my-rust-app\nStack: Rust, egui\nMatched files & symbols:\n- src/router.rs".into(),
                    estimated_tokens: 4800,
                    budget_label: "Write: Cloud · OpenAI · Check: Cloud · Claude (~4800 tokens)".into(),
                }),
                ..Default::default()
            };
            let att_h = if use_pinned_lab_footer(layout, width) {
                760.0
            } else {
                1080.0
            };
            let mut out_att = egui::FullOutput::default();
            for _ in 0..2 {
                out_att = ctx_p.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, att_h))),
                        ..Default::default()
                    },
                    |ctx| {
                        let pinned = use_pinned_lab_footer(layout, width);
                        if pinned {
                            egui::TopBottomPanel::bottom("proj_attached_footer")
                                .min_height(compact_footer_min_height(&st_attached, &proj_view))
                                .show(ctx, |ui| {
                                    render_lab_compact_footer(ui, &p_p, &proj_view, &mut st_attached, &mut p_actions);
                                });
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            if pinned {
                                render_lab_with_footer_mode(ui, &p_p, &proj_view, &mut st_attached, pinned, &mut p_actions);
                            } else {
                                ScrollArea::vertical().show(ui, |ui| {
                                    render_lab_with_footer_mode(ui, &p_p, &proj_view, &mut st_attached, pinned, &mut p_actions);
                                });
                            }
                        });
                    },
                );
            }
            let att_texts = assert_painted_texts_clean(&out_att, width, &format!("proj attached w={width}"));
            assert!(att_texts.iter().any(|(t, _)| t == "Project: my-rust-app"));
            assert!(att_texts.iter().any(|(t, _)| t == "Project context"));
            assert!(att_texts.iter().any(|(t, _)| t == "Recent folders"));
            assert!(att_texts.iter().any(|(t, _)| t == "Clear recent"));
            assert!(att_texts.iter().any(|(t, _)| t == "Workspace folders"));
            assert!(att_texts.iter().any(|(t, _)| t == "Hide context preview"));
            if use_pinned_lab_footer(layout, width) {
                if let Some((_, eng_rect)) = att_texts.iter().find(|(t, _)| t == "Refine") {
                    assert!(
                        eng_rect.bottom() <= 760.0,
                        "Refine CTA pushed below fold at Compact w={width}: {eng_rect:?}"
                    );
                } else {
                    panic!("Refine CTA missing at Compact w={width}");
                }
            } else {
                assert!(
                    att_texts.iter().any(|(t, _)| t == "Refine"),
                    "Refine CTA missing at w={width}"
                );
            }
        }

        // Zero-budget state honestly warns that project context will be omitted.
        let zero_view = proj_fx.view(&proj_settings, &proj_models, true, (false, false, false));
        let (ctx_z, p_z) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let mut st_zero = LabUiState {
            draft: "Huge draft".into(),
            project_folder: Some(r"C:\dev\my-rust-app".into()),
            show_project_popover: true,
            project_preview: Some(crate::project_context::ProjectContextPreview {
                project_name: "my-rust-app".into(),
                stack_tags: vec!["Rust".into()],
                commands: vec![],
                files_count: 42,
                truncated: false,
                is_code_project: true,
                matched_files: vec![],
                preview_body: String::new(),
                estimated_tokens: 0,
                budget_label: "On-device (~0 tokens)".into(),
            }),
            ..Default::default()
        };
        let mut z_actions = Vec::new();
        let mut z_out = egui::FullOutput::default();
        for _ in 0..2 {
            z_out = ctx_z.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(840.0, 900.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_lab_project_popover(ui, &p_z, &zero_view, &mut st_zero, false, &mut z_actions);
                    });
                },
            );
        }
        let z_texts = assert_painted_texts_clean(&z_out, 840.0, "proj zero budget");
        assert!(z_texts.iter().any(|(t, _)| t.contains("project context will be omitted")));
        assert!(!z_texts.iter().any(|(t, _)| t.contains("Using project overview & layout")));
        let _ = &mut proj_fx;
    }

    #[test]
    fn lab_top_cta_shows_only_when_bottom_cta_below_fold() {
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = std::collections::VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let file_import = crate::engine::FileImportSnapshot::default();
        let local_models = vec!["qwen3:4b".to_owned()];

        macro_rules! make_view {
            ($settings:expr) => {
                UiView {
                    page: Page::Lab,
                    settings: $settings,
                    snap: &snap,
                    levels: &levels,
                    history: &[],
                    history_stats: &history_stats,
                    favorites: &[],
                    vocab_suggestions: &[],
                    models: &local_models,
                    ollama_available: true,
                    mics: &[],
                    model_status: &model_status,
                    update_status: &update_status,
                    api_keys_present: (true, true, true),
                    elevenlabs_key_present: false,
                    hotkey_display: "Ctrl + Space",
                    hotkey_parts: &[],
                    demo_recording: false,
                    demo_score_tooltip: false,
                    retained: &[],
                    clipboard_recovery: false,
                    assistant_reply: None,
                    assistant_speaking: false,
                    meeting_active: false,
                    meeting_summarizing: false,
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
                    feature_options_open: None,
                    engine_popover_open: None,
                }
            };
        }

        let run_lab_frames = |ctx: &egui::Context,
                              p: &Palette,
                              view: &UiView<'_>,
                              state: &mut LabUiState,
                              layout: crate::theme::LayoutId,
                              w: f32,
                              h: f32,
                              frames: usize,
                              events: Vec<egui::Event>,
                              actions: &mut Vec<UiAction>|
         -> egui::FullOutput {
            let mut out = egui::FullOutput::default();
            for i in 0..frames {
                let frame_events = if i + 1 == frames {
                    events.clone()
                } else {
                    Vec::new()
                };
                out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                        events: frame_events,
                        ..Default::default()
                    },
                    |ctx| {
                        let pinned = use_pinned_lab_footer(layout, w);
                        if pinned {
                            egui::TopBottomPanel::bottom("lab_top_cta_compact_footer")
                                .min_height(compact_footer_min_height(state, view))
                                .show(ctx, |ui| {
                                    render_lab_compact_footer(ui, p, view, state, actions);
                                });
                        }
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ScrollArea::vertical().show(ui, |ui| {
                                render_lab_with_footer_mode(ui, p, view, state, pinned, actions);
                            });
                        });
                    },
                );
            }
            out
        };

        let collect_clean = |out: &egui::FullOutput, width: f32, label: &str| -> Vec<(String, Rect)> {
            let mut texts = Vec::new();
            for clipped in &out.shapes {
                collect_text_rects(&clipped.shape, &mut texts);
            }
            assert!(!texts.is_empty(), "{label}: expected painted texts");
            for (txt, rect) in &texts {
                assert!(
                    rect.left() >= -0.5 && rect.right() <= width + 1.0,
                    "{label}: `{txt}` ({rect:?}) overflowed width {width}"
                );
            }
            texts
        };

        // 1. Short draft (840x760, Sidebar, pinned_footer = false): only bottom Engineer button appears.
        let mut sidebar_settings = crate::storage::Settings::default();
        sidebar_settings.layout = crate::theme::LayoutId::Sidebar;
        let view_sidebar = make_view!(&sidebar_settings);
        let (ctx1, p1) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let mut st_short = LabUiState {
            draft: "Write a short prompt for code review.".into(),
            ..Default::default()
        };
        let mut a1 = Vec::new();
        let out_short = run_lab_frames(
            &ctx1,
            &p1,
            &view_sidebar,
            &mut st_short,
            crate::theme::LayoutId::Sidebar,
            840.0,
            760.0,
            3,
            Vec::new(),
            &mut a1,
        );
        let short_texts = collect_clean(&out_short, 840.0, "short draft");
        let short_eng: Vec<Rect> = short_texts
            .iter()
            .filter(|(t, _)| t == "Refine")
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(short_eng.len(), 1, "expected only 1 Refine CTA for short draft: {short_eng:?}");
        assert!(short_eng[0].top() > 300.0, "expected bottom Refine CTA, got {:?}", short_eng[0]);

        // 2. Long draft (840x560, Sidebar, pinned_footer = false): small top Engineer appears in Draft header & clicking emits LabEngineer.
        let long_draft = (1..=35)
            .map(|i| format!("{i}. Verify requirement #{i} across desktop and compact layouts."))
            .collect::<Vec<_>>()
            .join("\n");
        let (ctx2, p2) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let mut st_long = LabUiState {
            draft: long_draft.clone(),
            ..Default::default()
        };
        let mut a2 = Vec::new();
        let out_long = run_lab_frames(
            &ctx2,
            &p2,
            &view_sidebar,
            &mut st_long,
            crate::theme::LayoutId::Sidebar,
            840.0,
            560.0,
            3,
            Vec::new(),
            &mut a2,
        );
        let long_texts = collect_clean(&out_long, 840.0, "long draft");
        let top_eng_rect = long_texts
            .iter()
            .filter(|(t, r)| t == "Refine" && r.top() < 220.0)
            .map(|(_, r)| *r)
            .next()
            .expect("expected compact top Refine CTA in Draft header for long draft");
        assert!(top_eng_rect.height() <= 26.0, "top CTA text height unexpected: {top_eng_rect:?}");
        assert!(top_eng_rect.right() <= 840.0);

        let click_pos = top_eng_rect.center();
        let _ = run_lab_frames(
            &ctx2,
            &p2,
            &view_sidebar,
            &mut st_long,
            crate::theme::LayoutId::Sidebar,
            840.0,
            560.0,
            1,
            vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut a2,
        );
        assert!(
            a2.iter().any(|a| matches!(a, UiAction::LabEngineer { .. })),
            "clicking top Engineer CTA must emit UiAction::LabEngineer, got {a2:?}"
        );

        // 3. Long scored draft (has_fresh_grade = true, is_paste_ready = false, checked gap): shows small top Refine CTA & clicking emits LabEngineer.
        let (ctx3, p3) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let mut st_scored = LabUiState {
            draft: long_draft.clone(),
            assessment: Some(sample_assessment(Some(7.0))),
            assessment_stale: false,
            selected_gaps: [0usize].into_iter().collect(),
            ..Default::default()
        };
        let mut a3 = Vec::new();
        let out_scored = run_lab_frames(
            &ctx3,
            &p3,
            &view_sidebar,
            &mut st_scored,
            crate::theme::LayoutId::Sidebar,
            840.0,
            560.0,
            3,
            Vec::new(),
            &mut a3,
        );
        let scored_texts = collect_clean(&out_scored, 840.0, "long scored draft");
        let top_refine_rect = scored_texts
            .iter()
            .filter(|(t, r)| t == "Refine" && r.top() < 220.0)
            .map(|(_, r)| *r)
            .next()
            .expect("expected compact top Refine CTA in Draft header for long scored draft");
        let refine_pos = top_refine_rect.center();
        let _ = run_lab_frames(
            &ctx3,
            &p3,
            &view_sidebar,
            &mut st_scored,
            crate::theme::LayoutId::Sidebar,
            840.0,
            560.0,
            1,
            vec![
                egui::Event::PointerMoved(refine_pos),
                egui::Event::PointerButton {
                    pos: refine_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: refine_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut a3,
        );
        assert!(
            a3.iter().any(|a| matches!(a, UiAction::LabEngineer { .. })),
            "clicking top Refine CTA must emit UiAction::LabEngineer, got {a3:?}"
        );

        // 4. Compact (480x760, Compact, pinned_footer = true) with long draft: only 1 Engineer CTA in pinned footer, none in top header.
        let mut compact_settings = crate::storage::Settings::default();
        compact_settings.layout = crate::theme::LayoutId::Compact;
        let view_compact = make_view!(&compact_settings);
        let (ctx4, p4) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let mut st_compact = LabUiState {
            draft: long_draft,
            ..Default::default()
        };
        let mut a4 = Vec::new();
        let out_compact = run_lab_frames(
            &ctx4,
            &p4,
            &view_compact,
            &mut st_compact,
            crate::theme::LayoutId::Compact,
            480.0,
            760.0,
            3,
            Vec::new(),
            &mut a4,
        );
        let compact_texts = collect_clean(&out_compact, 480.0, "compact long draft");
        let compact_eng: Vec<Rect> = compact_texts
            .iter()
            .filter(|(t, _)| t == "Refine")
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(compact_eng.len(), 1, "expected only 1 Refine CTA in Compact: {compact_eng:?}");
        assert!(compact_eng[0].top() > 600.0, "expected Refine CTA in pinned Compact footer: {:?}", compact_eng[0]);
    }

    #[test]
    fn hero_status_matches_builtin_and_cloud_ai_and_hands_free_copy() {
        let (_ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut settings = crate::storage::Settings::default();
        let snap_idle = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 1,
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
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let empty_installed = std::collections::HashSet::new();
        let mut builtin_installed = std::collections::HashSet::new();
        builtin_installed.insert("qwen2.5-1.5b".to_owned());
        let idle_llm = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            running: false,
            model_id: None,
            cpu_fallback: false,
            in_flight: 0,
            idle_unload_secs: 180,
            last_error: None,
        };
        let fi = crate::engine::FileImportSnapshot::default();

        #[allow(clippy::too_many_arguments)]
        fn make_hero_view<'a>(
            settings: &'a crate::storage::Settings,
            snap: &'a crate::app::Snap,
            levels: &'a std::collections::VecDeque<f32>,
            history_stats: &'a crate::ui::HistoryStatsView,
            model_status: &'a crate::ui::ModelStatusSnapshot,
            update_status: &'a crate::updater::UpdateSnapshot,
            local_llm_status: &'a crate::local_llm::LocalLlmStatus,
            fi: &'a crate::engine::FileImportSnapshot,
            ollama_available: bool,
            api_keys: (bool, bool, bool),
            installed: &'a std::collections::HashSet<String>,
        ) -> UiView<'a> {
            UiView {
                page: Page::Dictate,
                settings,
                snap,
                levels,
                history: &[],
                history_stats,
                favorites: &[],
                vocab_suggestions: &[],
                models: &[],
                ollama_available,
                mics: crate::ui::test_default_mics(),
                model_status,
                update_status,
                api_keys_present: api_keys,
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
                meeting_summarizing: false,
                file_import: fi,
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
                local_llm_status,
                installed_local_llm_ids: installed,
                vibe_stats: &crate::ui::test_stores().vibe_stats,
                active_call: None,
                tour_registry: &crate::ui::test_stores().tour_registry,
                checklist: &crate::ui::test_stores().checklist,
                mic_quiz: &crate::ui::test_stores().mic_quiz,
                stacked_in_flight: 0,
                deeplink_os_registered: false,
                feature_options_open: None,
                engine_popover_open: None,
            }
        }

        // 1. cleanup = false -> "ready, local speech"
        settings.cleanup = false;
        assert_eq!(
            hero_ready_status(
                &p,
                &make_hero_view(
                    &settings, &snap_idle, &levels, &history_stats, &model_status, &update_status,
                    &idle_llm, &fi, false, (false, false, false), &empty_installed
                )
            ).0,
            "ready, local speech"
        );

        // 2. cleanup = true + cloud key -> "ready, cloud AI"
        settings.cleanup = true;
        settings.cloud_enabled = true;
        assert_eq!(
            hero_ready_status(
                &p,
                &make_hero_view(
                    &settings, &snap_idle, &levels, &history_stats, &model_status, &update_status,
                    &idle_llm, &fi, false, (true, false, false), &empty_installed
                )
            ).0,
            "ready, cloud AI"
        );

        // 3. cleanup = true + Built-in AI installed (even when Ollama offline) -> "ready, local AI"
        settings.cloud_enabled = false;
        settings.local_ai_backend = crate::storage::LocalAiBackend::Auto;
        assert_eq!(
            hero_ready_status(
                &p,
                &make_hero_view(
                    &settings, &snap_idle, &levels, &history_stats, &model_status, &update_status,
                    &idle_llm, &fi, false, (false, false, false), &builtin_installed
                )
            ).0,
            "ready, local AI"
        );

        // 4. cleanup = true + nothing installed -> "ready, AI off"
        assert_eq!(
            hero_ready_status(
                &p,
                &make_hero_view(
                    &settings, &snap_idle, &levels, &history_stats, &model_status, &update_status,
                    &idle_llm, &fi, false, (false, false, false), &empty_installed
                )
            ).0,
            "ready, AI off"
        );

        // 5. Recording subtitle distinguishes hands-free vs push-to-talk copy
        let snap_rec = crate::app::Snap {
            phase: crate::engine::Phase::Recording,
            started: Some(std::time::Instant::now()),
            ..snap_idle.clone()
        };
        let rec_view = make_hero_view(
            &settings, &snap_rec, &levels, &history_stats, &model_status, &update_status,
            &idle_llm, &fi, false, (false, false, false), &builtin_installed,
        );
        let idle_view = make_hero_view(
            &settings, &snap_idle, &levels, &history_stats, &model_status, &update_status,
            &idle_llm, &fi, false, (false, false, false), &builtin_installed,
        );
        let (ctx_idle, _) = test_egui_ctx(ThemeId::WarmCharcoal);
        let idle = ctx_idle.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_dictate(ui, &p, &idle_view, &mut DictateUiState::default(),
                    &mut false, &mut false, &mut Vec::new());
            });
        });
        let mut idle_labels = Vec::new();
        for c in &idle.shapes {
            collect_text_rects(&c.shape, &mut idle_labels);
        }
        assert!(idle_labels.iter().any(|(text, rect)| text.contains("Finish")
            && text.contains("Discard") && text.contains("History") && rect.right() <= 480.0),
            "Show both choices before the microphone starts");
        let missing = crate::app::Snap {
            engine: crate::engine::EngineState::Unavailable("Missing speech model".into()),
            ..snap_idle.clone()
        };
        let missing_view = make_hero_view(
            &settings, &missing, &levels, &history_stats, &model_status, &update_status,
            &idle_llm, &fi, false, (false, false, false), &builtin_installed,
        );
        let out = ctx_idle.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_dictate(ui, &p, &missing_view, &mut DictateUiState::default(),
                    &mut false, &mut false, &mut Vec::new());
            });
        });
        let mut labels = Vec::new();
        for c in &out.shapes {
            collect_text_rects(&c.shape, &mut labels);
        }
        assert!(!labels.iter().any(|(s, _)| s == "Ready when you are"));
        for needle in ["Speech unavailable", "Missing speech model", "Open Voice & AI"] {
            assert!(labels.iter().any(|(s,r)| s.contains(needle) && r.right() <= 480.0 && r.bottom() <= 760.0), "{needle}");
        }
        for size in [vec2(480.0, 760.0), vec2(960.0, 720.0)] {
            let mut actions = Vec::new();
            let mut labels: Vec<(String, Rect)> = Vec::new();
            for click in [None, None, Some(true), Some(false)] {
                let events = click.map(|pressed| {
                    let pos = labels.iter().find(|(s, _)| s == "Set up speech").expect("the button").1.center();
                    let button = egui::PointerButton::Primary;
                    vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() }]
                });
                let out = ctx_idle.run(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    events: events.unwrap_or_default(),
                    ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_dictate(ui, &p, &missing_view, &mut DictateUiState { speech_missing: true, ..Default::default() },
                            &mut false, &mut false, &mut actions);
                    });
                });
                labels.clear();
                for c in &out.shapes {
                    collect_text_rects(&c.shape, &mut labels);
                }
            }
            assert!(actions.iter().any(|a| matches!(a, UiAction::SetUpSpeech)));
            assert!(labels.iter().any(|(s, _)| s == "Speech isn't set up yet"));
            assert!(!labels.iter().any(|(s, _)| s.contains("Missing speech model")), "no file paths for a new user");
        }
        let (ctx_hf, _) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut dictate_ui = DictateUiState {
            hands_free: true,
            ..Default::default()
        };
        let mut show_how = false;
        let mut recent_open = true;
        let mut actions = Vec::new();
        let out_hf = ctx_hf.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(840.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_dictate(ui, &p, &rec_view, &mut dictate_ui, &mut show_how, &mut recent_open, &mut actions);
                });
            },
        );
        let mut hf_texts = Vec::new();
        for c in &out_hf.shapes {
            collect_shape_texts(&c.shape, &mut hf_texts);
        }
        assert!(
            hf_texts.iter().any(|t| t.contains("Tap your hotkey again to finish.")),
            "expected hands-free copy, got {hf_texts:?}"
        );

        dictate_ui.hands_free = false;
        let out_ptt = ctx_hf.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(840.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_dictate(ui, &p, &rec_view, &mut dictate_ui, &mut show_how, &mut recent_open, &mut actions);
                });
            },
        );
        let mut ptt_texts = Vec::new();
        for c in &out_ptt.shapes {
            collect_shape_texts(&c.shape, &mut ptt_texts);
        }
        assert!(
            ptt_texts.iter().any(|t| t.contains("Release your hotkey to finish.")),
            "expected push-to-talk copy, got {ptt_texts:?}"
        );

        for theme in ThemeId::ALL {
            let (ctx, palette) = test_egui_ctx(theme);
            let mut controls = DictateUiState { voice_test: true, ..Default::default() };
            let mut frame = |events| {
                let mut actions = Vec::new();
                let out = ctx.run(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 760.0))),
                    events,
                    ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_dictate(ui, &palette, &rec_view, &mut controls, &mut false, &mut false, &mut actions);
                    });
                });
                let mut labels = Vec::new();
                for c in &out.shapes {
                    collect_text_rects(&c.shape, &mut labels);
                }
                for name in ["Finish", "Discard", "Voice test"] {
                    assert!(labels.iter().any(|(t, rect)| t == name && rect.right() <= 400.0 && rect.bottom() < 100.0), "{theme:?} {name}");
                }
                assert!(labels.iter().any(|(t, _)| t.contains("Home and History")));
                assert!(labels.iter().any(|(t, _)| t.contains("Discard") && t.contains("Esc")));
                actions
            };
            let key = |key| vec![egui::Event::Key {
                key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }];
            frame(vec![]);
            frame(key(egui::Key::Tab));
            assert!(matches!(frame(key(egui::Key::Enter)).as_slice(), [UiAction::FinishDictation]));
            frame(key(egui::Key::Tab));
            assert!(matches!(frame(key(egui::Key::Space)).as_slice(), [UiAction::CancelDictation]));
        }
    }

    #[test]
    fn vocab_chips_truncate_long_words_without_overlapping_buttons() {
        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let long_word = "SupercalifragilisticexpialidociousPneumonoultramicroscopicsilicovolcanoconiosis".to_owned();
        let words = vec![long_word];
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(260.0, 200.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(240.0);
                    render_vocab_chips(ui, &p, &words, &mut actions);
                });
            },
        );
        let mut rects = Vec::new();
        for c in &out.shapes {
            collect_text_rects(&c.shape, &mut rects);
        }
        let (word_txt, word_rect) = rects
            .iter()
            .find(|(t, _)| t.starts_with("Super"))
            .expect("expected rendered truncated vocab chip word");
        assert!(word_txt.ends_with('…'), "long vocab token must be truncated with ellipsis: {word_txt}");
        let plus_rect = rects
            .iter()
            .find(|(t, _)| t == "+")
            .map(|(_, r)| *r)
            .expect("expected '+' action on vocab chip");
        assert!(
            word_rect.right() <= plus_rect.left() + 1.0,
            "truncated vocab text ({}) overlapped '+' button ({})",
            word_rect.right(),
            plus_rect.left()
        );
        assert!(
            word_rect.right() <= 248.0,
            "vocab chip overflowed container: right={}",
            word_rect.right()
        );
    }

    #[test]
    fn home_hierarchy_renders_recent_expanded_and_tips_below() {
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 1,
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
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let fi = crate::engine::FileImportSnapshot::default();
        let history = vec![crate::storage::HistoryEntry {
            when: "2026-12-06 09:00".into(),
            unix: 1_796_576_400,
            raw: "Quarterly roadmap review".into(),
            cleaned: "Quarterly roadmap review".into(),
            seconds: 12.0,
            processing_secs: 0.3,
            engine: "parakeet".into(),
            outcome: "saved".into(),
            app_name: String::new(),
            app_icon: None,
            kind: "file_import".into(),
            ..Default::default()
        }];
        let suggestions = vec!["Antigravity".to_owned()];
        let mut installed = std::collections::HashSet::new();
        installed.insert("qwen2.5-1.5b".to_owned());
        let idle_llm = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            running: false,
            model_id: None,
            cpu_fallback: false,
            in_flight: 0,
            idle_unload_secs: 180,
            last_error: None,
        };

        let mut view = UiView {
            page: Page::Dictate,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &history,
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &suggestions,
            models: &[],
            ollama_available: false,
            mics: crate::ui::test_default_mics(),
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
            meeting_summarizing: false,
            file_import: &fi,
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
            local_llm_status: &idle_llm,
            installed_local_llm_ids: &installed,
            vibe_stats: &crate::ui::test_stores().vibe_stats,
            active_call: None,
            tour_registry: &crate::ui::test_stores().tour_registry,
            checklist: &crate::ui::test_stores().checklist,
            mic_quiz: &crate::ui::test_stores().mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
            feature_options_open: None,
            engine_popover_open: None,
        };

        for width in [960.0_f32, 480.0_f32] {
            let (ctx, p) = test_egui_ctx(ThemeId::ClassicBlueprint);
            let mut dictate_ui = DictateUiState::default();
            let mut show_how = false;
            let mut recent_open = true;
            let mut actions = Vec::new();
            let mut full_out = egui::FullOutput::default();
            for _ in 0..2 {
                full_out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 1800.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                render_dictate(ui, &p, &view, &mut dictate_ui, &mut show_how, &mut recent_open, &mut actions);
                            });
                        });
                    },
                );
            }
            let mut items = Vec::new();
            for c in &full_out.shapes {
                collect_text_rects(&c.shape, &mut items);
            }
            let joined: String = items.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert_no_tofu_glyphs(&joined, &format!("Home 3-tier {width}"));
            assert!(!joined.contains("0 MB VRAM idle"), "idle Local AI noise should be hidden");
            assert!(joined.contains("Local import"), "Recent file_import must show non-duplicated Local import label");
            assert!(joined.contains("Audio file"), "Recent must badge file_import entries");
            assert!(!joined.contains("Latest dictations"), "Redundant Latest dictations label must be removed");
            assert!(joined.contains("To Writing"), "Full Workspace Recent rows must show To Writing");
            let y_of = |needle: &str| {
                items
                    .iter()
                    .find(|(t, _)| t.starts_with(needle))
                    .map(|(_, r)| r.top())
                    .unwrap_or_else(|| panic!("missing '{needle}' at w={width}"))
            };
            let hero_y = y_of("Ready when you are");
            let quiet_y = y_of("Quiet Mode:");
            let voice_btn_y = y_of("Voice test");
            let audio_btn_y = y_of("Audio file");
            let recent_y = y_of("Recent");
            let vocab_y = y_of("Suggested vocabulary");
            let tip_y = y_of("TIP");
            assert!(hero_y < quiet_y, "hero < integrated utility rail");
            assert!(quiet_y < recent_y && voice_btn_y < recent_y && audio_btn_y < recent_y, "utility rail < Recent");
            assert!(recent_y < vocab_y && vocab_y < tip_y, "Recent < Suggested vocab < Tips");
            if width >= 540.0 {
                assert!((quiet_y - voice_btn_y).abs() < 4.0 && (quiet_y - audio_btn_y).abs() < 4.0, "hero utility rail must sit on one row at {width}");
            }
        }

        // LoadedCpu state renders "Stop local AI" (never "Unload GPU")
        let cpu_llm = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            running: true,
            model_id: Some("qwen2.5-1.5b".into()),
            cpu_fallback: true,
            in_flight: 0,
            idle_unload_secs: 180,
            last_error: None,
        };
        view.local_llm_status = &cpu_llm;
        let (ctx_cpu, p_cpu) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut dictate_ui = DictateUiState::default();
        let mut show_how = false;
        let mut recent_open = true;
        let mut actions = Vec::new();
        let out_cpu = ctx_cpu.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(840.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_dictate(ui, &p_cpu, &view, &mut dictate_ui, &mut show_how, &mut recent_open, &mut actions);
                });
            },
        );
        let mut cpu_texts = Vec::new();
        for c in &out_cpu.shapes {
            collect_shape_texts(&c.shape, &mut cpu_texts);
        }
        assert!(cpu_texts.iter().any(|t| t == "Stop local AI"));
        assert!(!cpu_texts.iter().any(|t| t == "Unload GPU"));
    }

    #[test]
    fn home_drawer_priority_and_rail_switching_preserve_transcript_and_anchors() {
        let settings = crate::storage::Settings::default();
        for (drawer, expected_title, has_transcript, active_import) in [
            (HomeDrawer::VoiceTest, "Voice test monitor", false, false),
            (HomeDrawer::AudioFile, "Transcribe audio file", false, false),
            (HomeDrawer::VoiceTest, "Voice test monitor", true, false),
            (HomeDrawer::VoiceTest, "Transcribe audio file", false, true),
        ] {
            let (ctx_d, p_d) = test_egui_ctx(ThemeId::ClassicBlueprint);
            let mut fi_d = crate::engine::FileImportSnapshot::default();
            if has_transcript {
                fi_d.transcript = "Existing audio transcript".into();
            }
            if active_import {
                fi_d.active = true;
                fi_d.file_name = "demo.wav".into();
            }
            let reg_d = TourRegistry::new();
            let view_d = UiView {
                file_import: &fi_d,
                tour_registry: &reg_d,
                ..crate::ui::make_test_view(Page::Dictate, &settings)
            };
            let mut dictate_ui = DictateUiState {
                active_drawer: drawer,
                ..Default::default()
            };
            let mut show_how = false;
            let mut recent_open = true;
            let mut actions = Vec::new();
            let out_d = ctx_d.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(840.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_dictate(ui, &p_d, &view_d, &mut dictate_ui, &mut show_how, &mut recent_open, &mut actions);
                    });
                },
            );
            let mut d_texts = Vec::new();
            for c in &out_d.shapes {
                collect_shape_texts(&c.shape, &mut d_texts);
            }
            assert!(
                d_texts.iter().any(|t| t == expected_title),
                "Drawer {drawer:?} (has_transcript={has_transcript}, active={active_import}) must render '{expected_title}'"
            );
            for anchor in ["dictate.sandbox", "dictate.audio_drop"] {
                assert!(
                    reg_d.rect_of(anchor).is_some(),
                    "Anchor {anchor} missing for drawer={drawer:?}, has_transcript={has_transcript}, active={active_import}"
                );
            }
        }

        // Clicking Audio file while VoiceTest is open with an existing transcript switches to AudioFile
        // without clearing the transcript; clicking Audio file again closes and clears it.
        let (ctx_s, p_s) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let fi_s = crate::engine::FileImportSnapshot {
            transcript: "Keep this transcript on switch".into(),
            ..Default::default()
        };
        let view_s = UiView {
            file_import: &fi_s,
            ..crate::ui::make_test_view(Page::Dictate, &settings)
        };
        let mut dictate_ui = DictateUiState {
            active_drawer: HomeDrawer::VoiceTest,
            ..Default::default()
        };
        let mut show_how = false;
        let mut recent_open = false;
        let mut actions = Vec::new();
        let mut audio_pos = Pos2::ZERO;
        for _ in 0..2 {
            let out = ctx_s.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(840.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_dictate(ui, &p_s, &view_s, &mut dictate_ui, &mut show_how, &mut recent_open, &mut actions);
                    });
                },
            );
            let mut rects = Vec::new();
            for c in &out.shapes {
                collect_text_rects(&c.shape, &mut rects);
            }
            audio_pos = rects
                .iter()
                .find(|(t, _)| t == "Audio file")
                .map(|(_, r)| r.center())
                .expect("Audio file rail button");
        }
        for pressed in [true, false] {
            actions.clear();
            let _ = ctx_s.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(840.0, 760.0))),
                    events: vec![
                        egui::Event::PointerMoved(audio_pos),
                        egui::Event::PointerButton {
                            pos: audio_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_dictate(ui, &p_s, &view_s, &mut dictate_ui, &mut show_how, &mut recent_open, &mut actions);
                    });
                },
            );
        }
        assert_eq!(dictate_ui.active_drawer, HomeDrawer::AudioFile);
        assert!(
            !actions.iter().any(|a| matches!(a, UiAction::ClearAudioFileImport)),
            "Switching from VoiceTest to AudioFile must NOT clear existing transcript"
        );
        for pressed in [true, false] {
            actions.clear();
            let _ = ctx_s.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(840.0, 760.0))),
                    events: vec![
                        egui::Event::PointerMoved(audio_pos),
                        egui::Event::PointerButton {
                            pos: audio_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_dictate(ui, &p_s, &view_s, &mut dictate_ui, &mut show_how, &mut recent_open, &mut actions);
                    });
                },
            );
        }
        assert_eq!(dictate_ui.active_drawer, HomeDrawer::None);
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::ClearAudioFileImport)),
            "Closing an active AudioFile drawer from the rail must clear existing transcript"
        );
    }

    #[test]
    fn puck_record_btn_uses_accessible_contrast_and_widget_info() {
        for theme in ThemeId::ALL {
            let p = theme.palette();
            let cr = crate::theme::contrast_ratio(p.rec_fg(), p.rec);
            assert!(
                cr >= 4.5,
                "{}: rec_fg vs rec = {cr:.2} (< 4.5)",
                theme.label()
            );
        }

        let (ctx, p) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let mut disabled_enabled = true;
        let mut active_enabled = false;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 200.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let dis_resp = widgets::puck_record_btn(ui, &p, false, false);
                    disabled_enabled = dis_resp.enabled();
                    let act_resp = widgets::puck_record_btn(ui, &p, true, true);
                    active_enabled = act_resp.enabled();
                });
            },
        );
        assert!(!disabled_enabled, "disabled puck_record_btn must report enabled() == false");
        assert!(active_enabled, "recording puck_record_btn must report enabled() == true");
    }

    #[test]
    fn sidebar_634_pins_lab_footer_with_single_engineer_and_honest_builtin_ai() {
        assert!(
            use_pinned_lab_footer(crate::theme::LayoutId::Sidebar, 634.0),
            "Sidebar with 634px content width stacks Draft+Annotations and must pin the footer"
        );
        assert!(
            !use_pinned_lab_footer(crate::theme::LayoutId::Desk, 760.0),
            "Wide Desk content should keep inline bottom CTA row"
        );

        let (ctx, p) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let mut settings = crate::storage::Settings::default();
        settings.layout = crate::theme::LayoutId::Sidebar;
        settings.local_ai_backend = crate::storage::LocalAiBackend::BuiltIn;
        settings.local_ai_model_id = "qwen2.5-1.5b".into();
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = std::collections::VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let file_import = crate::engine::FileImportSnapshot::default();
        let local_llm_status = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            running: false,
            model_id: None,
            cpu_fallback: false,
            in_flight: 0,
            idle_unload_secs: 60,
            last_error: None,
        };
        let installed_ids: std::collections::HashSet<String> =
            ["qwen2.5-1.5b".to_owned()].into_iter().collect();
        let stores = crate::ui::test_stores();
        let view = UiView {
            page: Page::Lab,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
            ollama_available: false,
            mics: crate::ui::test_default_mics(),
            model_status: &model_status,
            update_status: &update_status,
            api_keys_present: (false, false, false),
            elevenlabs_key_present: false,
            hotkey_display: "Ctrl + Space",
            hotkey_parts: &[],
            demo_recording: false,
            demo_score_tooltip: false,
            retained: &[],
            clipboard_recovery: false,
            assistant_reply: None,
            assistant_speaking: false,
            meeting_active: false,
            meeting_summarizing: false,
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
            local_llm_status: &local_llm_status,
            installed_local_llm_ids: &installed_ids,
            vibe_stats: &stores.vibe_stats,
            active_call: None,
            tour_registry: &stores.tour_registry,
            checklist: &stores.checklist,
            mic_quiz: &stores.mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
            feature_options_open: None,
            engine_popover_open: None,
        };
        let mut state = LabUiState {
            show_models_popover: true,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::SidePanel::left("test_sidebar")
                    .exact_width(216.0)
                    .show(ctx, |_ui| {});
                egui::TopBottomPanel::bottom("test_footer").show(ctx, |ui| {
                    render_lab_compact_footer(ui, &p, &view, &mut state, &mut actions);
                });
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p, &view, &mut state, true, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        for clipped in &out.shapes {
            collect_text_rects(&clipped.shape, &mut texts);
        }
        let eng_count = texts.iter().filter(|(t, _)| t == "Refine").count();
        assert_eq!(eng_count, 1, "must render exactly 1 Refine button");
        assert!(
            !texts.iter().any(|(t, _)| t.contains("Ollama offline")),
            "Built-in AI must never show false Ollama offline badge: {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|(t, _)| t.contains("Qwen 2.5 1.5B") || t.contains("Built-in")),
            "expected Built-in AI model name in header/popover: {texts:?}"
        );

        // If Auto selects missing local_ai_model_id while a different GGUF is downloaded,
        // resolved_local_stage_summary must reflect the Ollama fallback rather than a sibling GGUF.
        let mut auto_settings = crate::storage::Settings::default();
        auto_settings.local_ai_backend = crate::storage::LocalAiBackend::Auto;
        auto_settings.local_ai_model_id = "qwen2.5-3b".into();
        auto_settings.local_model = "qwen2.5:7b".into();
        let auto_view = UiView {
            settings: &auto_settings,
            ollama_available: false,
            installed_local_llm_ids: &installed_ids,
            local_llm_status: &local_llm_status,
            ..view
        };
        let (lbl, is_builtin, offline) = resolved_local_stage_summary(&auto_view, "");
        assert!(!is_builtin && offline && lbl == "qwen2.5:7b");

        // Under BuiltIn when runtime exists but selected GGUF is missing, Check Settings badge must show.
        let mut missing_gguf = crate::storage::Settings::default();
        missing_gguf.local_ai_backend = crate::storage::LocalAiBackend::BuiltIn;
        missing_gguf.local_ai_model_id = "qwen2.5-3b".into();
        let mut missing_state = LabUiState {
            show_models_popover: true,
            ..Default::default()
        };
        let mut missing_actions = Vec::new();
        let missing_view = UiView {
            settings: &missing_gguf,
            installed_local_llm_ids: &installed_ids,
            local_llm_status: &local_llm_status,
            ..view
        };
        let out_missing = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(
                        ui,
                        &p,
                        &missing_view,
                        &mut missing_state,
                        false,
                        &mut missing_actions,
                    );
                });
            },
        );
        let mut missing_texts = Vec::new();
        for clipped in &out_missing.shapes {
            collect_text_rects(&clipped.shape, &mut missing_texts);
        }
        assert!(
            missing_texts.iter().any(|(t, _)| t == "Check Settings"),
            "missing selected GGUF under BuiltIn must surface Check Settings: {missing_texts:?}"
        );
    }

    #[test]
    fn compact_480x760_empty_lab_shows_sample_prompt_above_fold_and_refine_default() {
        let (ctx, p) = test_egui_ctx(ThemeId::ClassicBlueprint);
        let mut settings = crate::storage::Settings::default();
        settings.layout = crate::theme::LayoutId::Compact;
        let view = crate::ui::make_test_view(Page::Lab, &settings);
        let mut state = LabUiState::default();
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::TopBottomPanel::bottom("compact_footer_test").show(ctx, |ui| {
                    render_lab_compact_footer(ui, &p, &view, &mut state, &mut actions);
                });
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p, &view, &mut state, true, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        for clipped in &out.shapes {
            collect_text_rects(&clipped.shape, &mut texts);
        }
        let sample_rect = texts
            .iter()
            .find(|(t, _)| t == "Try a sample prompt")
            .map(|(_, r)| *r)
            .expect("7E: Try a sample prompt must render on empty Compact 480x760");
        assert!(
            sample_rect.bottom() <= 700.0 && sample_rect.right() <= 480.0,
            "7E: Try a sample prompt must sit above the Compact 480x760 fold/footer, got {sample_rect:?}"
        );
        assert!(
            texts.iter().any(|(t, _)| t == "Refine"),
            "default unscored primary CTA must be Refine: {texts:?}"
        );

        // Verify wide scored/stale badges stay within 480px Compact width and unsaved_recovery banner is honest.
        let ready_assess = LabAssessmentView {
            score: Some(9.0),
            prev_score: None,
            summary: String::new(),
            gaps: Vec::new(),
            criteria: vec![
                ("clarity".into(), 4.5),
                ("context".into(), 4.5),
                ("task".into(), 4.5),
                ("constraints".into(), 4.5),
                ("success criteria".into(), 4.5),
                ("format".into(), 4.5),
            ],
            by: "Checker".into(),
            gap_tiers: Vec::new(),
            evaluated_rev: Some(1),
            ready_as_written: true,
            ceiling_reason: None,
        };
        let (badge, _) = readiness_badge(&p, Some(&ready_assess), false);
        assert!(
            badge.contains("Ready as written") && badge.contains("v1"),
            "0-gap 9/10 badge must state Ready as written with revision binding, got: {badge}"
        );

        let retained_items = vec![(
            "Canceled rewrite in memory only".to_owned(),
            "Draft recovery text".to_owned(),
        )];
        let mut unsaved_view = crate::ui::make_test_view(Page::Lab, &settings);
        unsaved_view.retained = &retained_items;
        let mut scored_state = LabUiState {
            draft: "Explore whether Writing and Tactile should share actions.".into(),
            assessment: Some(ready_assess),
            unsaved_recovery: true,
            ..Default::default()
        };
        let out_scored = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::TopBottomPanel::bottom("compact_footer_test_2").show(ctx, |ui| {
                    render_lab_compact_footer(ui, &p, &unsaved_view, &mut scored_state, &mut actions);
                });
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p, &unsaved_view, &mut scored_state, true, &mut actions);
                });
            },
        );
        let mut scored_texts = Vec::new();
        for clipped in &out_scored.shapes {
            collect_text_rects(&clipped.shape, &mut scored_texts);
        }
        let badge_rect = scored_texts
            .iter()
            .find(|(t, _)| t.contains("Ready as written"))
            .map(|(_, r)| *r)
            .expect("Ready as written badge must render in Compact 480x760");
        assert!(
            badge_rect.right() <= 480.0,
            "Ready as written badge must not overflow 480px width: {badge_rect:?}"
        );
        assert!(
            scored_texts
                .iter()
                .any(|(t, _)| t.contains("in memory only") && !t.contains("saved rewrite")),
            "7B: unsaved_recovery banner must report memory-only recovery, got: {scored_texts:?}"
        );
    }
}
