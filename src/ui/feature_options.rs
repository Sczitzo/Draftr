//! Per-window feature options, shared hardware/engine quick-switchers, and slim 3-tab App
//! Preferences.
//!
//! Zero Unicode missing glyphs (`segoeui.ttf` safe), `Order::Middle` scrims beneath
//! `Order::Foreground` popovers/sheets, zero-scroll compact inspector rows, bounded combos, and
//! full `480x760` Compact fit.

use crate::app::Page;
use crate::lantern_anim::{VoiceAnimState, VoicePalette};
use crate::lantern_style::LanternStyle;
use crate::local_llm;
use crate::storage::{
    Destination, LocalAiBackend, PromptProvider, PromptTarget, Style, CLAUDE_MODEL_PRESETS,
    GEMINI_MODEL_PRESETS, OPENAI_MODEL_PRESETS,
};
use crate::style_profile::{StyleCategory, StyleLevel};
use crate::theme::{blend, LayoutId, Palette};
use crate::ui::settings::{self, DEFAULT_MIC_LABEL};
use crate::ui::widgets::{self, Icon};
use crate::ui::{SettingsSection, SettingsUiState, UiAction, UiView};
use crate::winput;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Key,
    Layout, Margin, Modifiers, Order, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui,
};

pub const FEATURE_OPTIONS_SCRIM_ID: &str = "draftr-feature-options-scrim";
pub const FEATURE_OPTIONS_PANEL_ID: &str = "draftr-feature-options-panel";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum FeatureWindow {
    Home,
    Rewrite,
    PromptLab,
    Meetings,
    Scratchpad,
    Tasks,
    Dictionary,
    Insights,
}

impl FeatureWindow {
    pub fn from_page(page: Page) -> Option<Self> {
        match page {
            Page::Dictate => Some(Self::Home),
            Page::Transforms => Some(Self::Rewrite),
            Page::Lab => Some(Self::PromptLab),
            Page::Meetings => Some(Self::Meetings),
            Page::Scratchpad => Some(Self::Scratchpad),
            Page::Tasks => Some(Self::Tasks),
            Page::Dictionary => Some(Self::Dictionary),
            Page::Insights => Some(Self::Insights),
            Page::Style | Page::Settings | Page::Help => None,
        }
    }

    pub fn to_page(self) -> Page {
        match self {
            Self::Home => Page::Dictate,
            Self::Rewrite => Page::Transforms,
            Self::PromptLab => Page::Lab,
            Self::Meetings => Page::Meetings,
            Self::Scratchpad => Page::Scratchpad,
            Self::Tasks => Page::Tasks,
            Self::Dictionary => Page::Dictionary,
            Self::Insights => Page::Insights,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Home => "Home options",
            Self::Rewrite => "Rewrite options",
            Self::PromptLab => "Prompt Lab options",
            Self::Meetings => "Meetings options",
            Self::Scratchpad => "Scratchpad options",
            Self::Tasks => "Tasks options",
            Self::Dictionary => "Dictionary options",
            Self::Insights => "Insights & History options",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Rewrite => "Rewrite",
            Self::PromptLab => "Prompt Lab",
            Self::Meetings => "Meetings",
            Self::Scratchpad => "Scratchpad",
            Self::Tasks => "Tasks",
            Self::Dictionary => "Dictionary",
            Self::Insights => "Insights",
        }
    }

    pub fn allows_ai_pin(self) -> bool {
        matches!(self, Self::Rewrite | Self::Meetings)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum HomeOptionsTab {
    #[default]
    Capture,
    ToneStyle,
    LanternScreen,
}

impl HomeOptionsTab {
    pub const ALL: [Self; 3] = [Self::Capture, Self::ToneStyle, Self::LanternScreen];

    pub fn label(self) -> &'static str {
        match self {
            Self::Capture => "Capture",
            Self::ToneStyle => "Style",
            Self::LanternScreen => "Lantern",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LabOptionsTab {
    #[default]
    AiCloud,
    Coding,
}

impl LabOptionsTab {
    pub const ALL: [Self; 2] = [Self::AiCloud, Self::Coding];

    pub fn label(self) -> &'static str {
        match self {
            Self::AiCloud => "AI & Cloud",
            Self::Coding => "Coding",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SlimPrefsTab {
    #[default]
    LookMode,
    ShortcutsEngines,
    SystemConnections,
}

impl SlimPrefsTab {
    pub const ALL: [Self; 3] = [
        Self::LookMode,
        Self::ShortcutsEngines,
        Self::SystemConnections,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LookMode => "Look & Mode",
            Self::ShortcutsEngines => "Shortcuts & Engines",
            Self::SystemConnections => "System & Connections",
        }
    }

    /// Single source of truth: derives the visible 3-tab App Preferences bucket directly from
    /// `SettingsSection` so CLI flags (`--settings-section`), deeplinks, tours, and screenshot
    /// automation always stay in sync.
    pub fn from_section(section: SettingsSection) -> Self {
        match section {
            SettingsSection::Appearance => Self::LookMode,
            SettingsSection::General | SettingsSection::VoiceAi => Self::ShortcutsEngines,
            SettingsSection::Integrations | SettingsSection::PromptLab | SettingsSection::System => {
                Self::SystemConnections
            }
        }
    }

    pub fn default_section(self) -> SettingsSection {
        match self {
            Self::LookMode => SettingsSection::Appearance,
            Self::ShortcutsEngines => SettingsSection::General,
            Self::SystemConnections => SettingsSection::System,
        }
    }
}

pub struct FeatureOptionsUiState {
    pub open_window: Option<FeatureWindow>,
    pub home_tab: HomeOptionsTab,
    pub lab_tab: LabOptionsTab,
    pub engine_popover_open_for: Option<FeatureWindow>,
    pub confirm_clear_history: bool,
    pub lantern_preview: VoiceAnimState,
    pub lantern_preview_t: f64,
}

impl Default for FeatureOptionsUiState {
    fn default() -> Self {
        Self {
            open_window: None,
            home_tab: HomeOptionsTab::Capture,
            lab_tab: LabOptionsTab::AiCloud,
            engine_popover_open_for: None,
            confirm_clear_history: false,
            lantern_preview: VoiceAnimState::default(),
            lantern_preview_t: 0.0,
        }
    }
}

impl FeatureOptionsUiState {
    pub fn any_open(&self) -> bool {
        self.open_window.is_some() || self.engine_popover_open_for.is_some()
    }

    pub fn close_all(&mut self) {
        self.open_window = None;
        self.engine_popover_open_for = None;
        self.confirm_clear_history = false;
    }
}

/// Consistent trailing feature-options button placed in each feature window header.
pub fn render_feature_options_trigger(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    window: FeatureWindow,
    compact_icon_only: bool,
    actions: &mut Vec<UiAction>,
) -> Response {
    let active = view.feature_options_open == Some(window);
    let label_text = if compact_icon_only { "" } else { "Options" };
    let font = FontId::new(12.2, FontFamily::Name("semibold".into()));
    let text_w = if compact_icon_only {
        0.0
    } else {
        ui.fonts(|f| f.layout_no_wrap(label_text.to_owned(), font.clone(), p.fg).size().x)
    };
    let w = if compact_icon_only {
        30.0
    } else {
        28.0 + text_w + 10.0
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let a11y_label = format!("{} (Ctrl+,)", window.title());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &a11y_label));
    if window == FeatureWindow::Home {
        view.tour_registry.track("home.options", &resp);
    }

    let fill = if active {
        blend(p.surface, p.accent, if p.dark { 0.22 } else { 0.16 })
    } else if resp.hovered() {
        p.surface2
    } else {
        p.card_fill()
    };
    let border = if active || resp.hovered() || resp.has_focus() {
        p.accent
    } else {
        p.line_soft()
    };
    let fg = if active || resp.hovered() { p.fg } else { p.muted };

    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(
            if active || resp.has_focus() { 1.4_f32 } else { 1.0_f32 },
            border,
        ),
        StrokeKind::Inside,
    );

    let icon_rect = if compact_icon_only {
        Rect::from_center_size(rect.center(), vec2(14.0, 14.0))
    } else {
        Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), vec2(14.0, 14.0))
    };
    widgets::draw_icon(
        ui.painter(),
        icon_rect,
        Icon::Settings,
        if active { p.accent } else { fg },
    );
    if !compact_icon_only {
        ui.painter().text(
            pos2(rect.left() + 26.0, rect.center().y),
            Align2::LEFT_CENTER,
            label_text,
            font,
            fg,
        );
    }

    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(a11y_label);
    if resp.clicked() {
        if active {
            actions.push(UiAction::CloseFeatureOptions);
        } else {
            actions.push(UiAction::OpenFeatureOptions {
                window,
                home_tab: None,
                highlight: None,
            });
        }
    }
    resp
}

/// Short display label for the currently active microphone.
pub fn short_mic_label(view: &UiView<'_>) -> String {
    let raw = view.settings.microphone.trim();
    if raw.is_empty() {
        "Default mic".to_owned()
    } else if raw.chars().count() > 18 {
        let head: String = raw.chars().take(16).collect();
        format!("{head}...")
    } else {
        raw.to_owned()
    }
}

/// Short display label for a window's active AI model (including optional per-window pin and
/// honest runtime/installation/Ollama fallback status).
pub fn window_ai_chip_label(view: &UiView<'_>, window: FeatureWindow) -> (String, bool) {
    let pinned_id = match window {
        FeatureWindow::Rewrite => view.settings.rewrite_ai_model_override.as_deref(),
        FeatureWindow::Meetings => view.settings.meetings_ai_model_override.as_deref(),
        _ => None,
    }
    .map(str::trim)
    .filter(|s| !s.is_empty());

    if let Some(id) = pinned_id {
        if !view.local_llm_status.runtime_installed || !view.installed_local_llm_ids.contains(id) {
            return ("AI: Pinned unavailable".to_owned(), true);
        }
        if view.local_llm_status.last_error.is_some() {
            return ("AI: Built-in error".to_owned(), true);
        }
        let label = short_builtin_name(id);
        return (format!("AI: {label} (Pinned)"), true);
    }

    let backend = view.settings.local_ai_backend;
    let ollama_model = view.ollama_available.then_some(view.models).and_then(|models| {
        settings::find_installed_ollama_model(models, &view.settings.local_model)
    });
    let builtin_model = local_llm::active_builtin_model_entry(
        view.settings,
        view.installed_local_llm_ids,
    )
    .filter(|_| view.local_llm_status.runtime_installed);

    if let Some(model) = builtin_model {
        if view.local_llm_status.last_error.is_none() {
            return (format!("AI: {}", short_builtin_name(model.id)), false);
        }
        if let Some(ollama_model) = ollama_model.filter(|_| backend == LocalAiBackend::Auto) {
            return (format!("AI: Ollama ({ollama_model})"), false);
        }
        return ("AI: Built-in error".to_owned(), false);
    }
    if backend == LocalAiBackend::BuiltIn {
        return ("AI: Built-in unavailable".to_owned(), false);
    }
    if let Some(model) = ollama_model {
        (format!("AI: Ollama ({model})"), false)
    } else {
        ("AI: Unavailable".to_owned(), false)
    }
}

/// Compact quick-switcher chips (`Mic` and `AI`) for Home, Rewrite, and Meetings.
pub fn render_engine_quick_chips(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    window: FeatureWindow,
    show_mic: bool,
    show_ai: bool,
    actions: &mut Vec<UiAction>,
) {
    let open = view.engine_popover_open == Some(window);
    let max_w = ui.available_width().max(120.0);
    if show_mic {
        let mic_lbl = format!("Mic: {}", short_mic_label(view));
        let tip = if view.settings.microphone.trim().is_empty() {
            "Shared across Draftr: Windows default microphone. Click to switch or calibrate."
                .to_owned()
        } else {
            format!(
                "Shared across Draftr: {}. Click to switch or calibrate.",
                view.settings.microphone
            )
        };
        let resp = widgets::clickable_dropdown_chip(ui, p, Icon::Mic, &mic_lbl, max_w)
            .on_hover_text(tip);
        if resp.clicked() {
            actions.push(if open {
                UiAction::CloseEnginePopover
            } else {
                UiAction::ToggleEnginePopover(window)
            });
        }
    }
    if show_ai {
        let (ai_lbl, pinned) = window_ai_chip_label(view, window);
        let tip = if pinned {
            format!(
                "{ai_lbl} -- Pinned for {} only. Click to change or return to Draftr default.",
                window.short_name()
            )
        } else if window.allows_ai_pin() {
            format!(
                "{ai_lbl} -- Shared across Draftr. Click to switch or pin a separate model for {}.",
                window.short_name()
            )
        } else {
            format!(
                "{ai_lbl} -- Shared across Draftr. Click to switch local model or free GPU VRAM."
            )
        };
        let resp = widgets::clickable_dropdown_chip(ui, p, Icon::Sparkle, &ai_lbl, max_w)
            .on_hover_text(tip);
        if resp.clicked() {
            actions.push(if open {
                UiAction::CloseEnginePopover
            } else {
                UiAction::ToggleEnginePopover(window)
            });
        }
    }
}

/// Renders either the open Feature Options popover or the Shared Engine Quick-Switcher popover
/// as a zero-scroll, Apple-HIG compact inspector with strict `Order::Middle` scrim ->
/// `Order::Foreground` panel paint order.
#[allow(clippy::too_many_arguments)]
pub fn render_active_feature_overlay(
    ctx: &egui::Context,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut FeatureOptionsUiState,
    settings_ui: &mut SettingsUiState,
    meeting_include_system_audio: &mut bool,
    modal_above: bool,
    actions: &mut Vec<UiAction>,
) {
    let active_opts = state.open_window;
    let active_eng = state.engine_popover_open_for;
    if active_opts.is_none() && active_eng.is_none() {
        return;
    }

    let popup_open = ctx.memory(|m| m.any_popup_open());
    if !popup_open
        && !modal_above
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
    {
        state.close_all();
        return;
    }

    let screen = ctx.screen_rect();
    let compact = view.settings.layout == LayoutId::Compact || screen.width() < 620.0;

    // 1. Order::Middle scrim/backdrop (strictly beneath Foreground popover)
    let mut dismiss_outside = false;
    egui::Area::new(Id::new(FEATURE_OPTIONS_SCRIM_ID))
        .order(Order::Middle)
        .fade_in(false)
        .fixed_pos(screen.min)
        .interactable(!modal_above)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            let scrim_alpha = if compact {
                if p.dark { 126 } else { 72 }
            } else if p.dark {
                48
            } else {
                22
            };
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(scrim_alpha));
            if resp.clicked() && !popup_open && !modal_above {
                dismiss_outside = true;
            }
        });

    let top_inset = if compact { 60.0 } else { 58.0 };
    let panel_w = if compact {
        (screen.width() - 24.0).clamp(260.0, 456.0)
    } else {
        396.0
    };

    let panel_pos = if compact {
        egui::pos2(
            screen.left() + ((screen.width() - panel_w) * 0.5).max(8.0),
            screen.top() + top_inset,
        )
    } else {
        egui::pos2(
            (screen.right() - panel_w - 16.0).max(screen.left() + 10.0),
            screen.top() + top_inset,
        )
    };
    let area = egui::Area::new(Id::new(FEATURE_OPTIONS_PANEL_ID))
        .order(Order::Foreground)
        .fade_in(false)
        .fixed_pos(panel_pos)
        .default_width(panel_w)
        .constrain(true);

    let (title, scope_badge, scope_tint) = if let Some(win) = active_eng {
        let lbl = format!("{} - Mic & AI", win.short_name());
        (lbl, "Shared", Some(p.accent))
    } else if let Some(win) = active_opts {
        (win.title().to_owned(), "This window", Some(p.green))
    } else {
        return;
    };

    let mut close_clicked = false;
    area.show(ctx, |ui| {
        Frame::default()
            .fill(p.surface)
            .stroke(Stroke::new(1.2_f32, blend(p.line, p.accent, 0.45)))
            .corner_radius(CornerRadius::same(11))
            .inner_margin(Margin::symmetric(12, 9))
            .shadow(egui::epaint::Shadow {
                offset: [0, 6],
                blur: 20,
                spread: 0,
                color: Color32::from_black_alpha(if p.dark { 150 } else { 48 }),
            })
            .show(ui, |ui| {
                let inner_w = (panel_w - 24.0).max(220.0);
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);

                // Compact header: title + scope pill + 24px painted X close button
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new(&title)
                            .font(FontId::new(13.5, FontFamily::Name("semibold".into())))
                            .color(p.fg),
                    );
                    widgets::badge(ui, p, scope_badge, scope_tint);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if crate::ui::scratchpad_tasks::close_icon_btn(
                            ui,
                            p,
                            Some(Id::new("feature_opts_close")),
                            24.0,
                            "Close (Esc)",
                        )
                        .clicked()
                        {
                            close_clicked = true;
                        }
                    });
                });
                ui.add_space(6.0);

                // Zero-scroll direct body — popover shrink-wraps its compact inspector rows
                if let Some(win) = active_eng {
                    render_engine_quick_switcher_body(ui, p, view, win, actions);
                } else if let Some(win) = active_opts {
                    render_window_options_body(
                        ui,
                        p,
                        view,
                        win,
                        state,
                        settings_ui,
                        meeting_include_system_audio,
                        actions,
                    );
                }
            });
    });

    if dismiss_outside || close_clicked {
        state.close_all();
    }
}

/// Apple Control Center / macOS grouped-inspector inset container with optional eyebrow.
fn compact_group(ui: &mut Ui, p: &Palette, eyebrow: Option<&str>, add_rows: impl FnOnce(&mut Ui)) {
    if let Some(hdr) = eyebrow {
        ui.label(
            RichText::new(hdr)
                .font(FontId::new(10.5, FontFamily::Name("semibold".into())))
                .color(p.muted),
        );
        ui.add_space(2.0);
    }
    let avail = ui.available_width();
    Frame::default()
        .fill(blend(p.surface, p.bg, 0.42))
        .stroke(Stroke::new(1.0_f32, p.line.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            let w = (avail - 20.0).max(160.0);
            ui.set_width(w);
            ui.set_max_width(w);
            ui.spacing_mut().item_spacing.y = 3.0;
            add_rows(ui);
        });
}

fn compact_divider(ui: &mut Ui, p: &Palette) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, p.line.gamma_multiply(0.38)),
    );
}

/// Single-line 24px inspector toggle row (`label + (?) tip` on left, mini toggle on right).
fn compact_toggle_row(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    help: Option<&str>,
    value: &mut bool,
) -> (bool, Response) {
    let mut changed = false;
    let avail = ui.available_width();
    let gap = 8.0_f32;
    let left_w = (avail - widgets::TOGGLE_WIDTH - gap).max(80.0);
    let resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(
                vec2(left_w, 24.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_width(left_w);
                    ui.set_max_width(left_w);
                    widgets::label_with_help(ui, p, label, 12.5, false, help);
                },
            );
            if widgets::pill_toggle(ui, p, value).changed() {
                changed = true;
            }
        })
        .response;
    (changed, resp)
}

/// Single-line 26px inspector control row (`label + (?) tip` on left, fixed-width right slot
/// using `Layout::left_to_right` so `ComboBox`/`segmented`/`shortcut_well` never sit inside RTL).
fn compact_control_row(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    help: Option<&str>,
    right_w: f32,
    add_right: impl FnOnce(&mut Ui),
) -> Response {
    let avail = ui.available_width();
    let gap = 8.0_f32;
    let clamped_rw = right_w.min((avail - 92.0).max(90.0));
    let left_w = (avail - clamped_rw - gap).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            vec2(left_w, 26.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_width(left_w);
                ui.set_max_width(left_w);
                widgets::label_with_help(ui, p, label, 12.5, false, help);
            },
        );
        ui.allocate_ui_with_layout(
            vec2(clamped_rw, 26.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_width(clamped_rw);
                ui.set_max_width(clamped_rw);
                add_right(ui);
            },
        );
    })
    .response
}

fn short_builtin_name(id: &str) -> String {
    let full = local_llm::find_catalog_entry(id)
        .map(|e| e.name)
        .unwrap_or(id);
    full.split(" (").next().unwrap_or(full).to_owned()
}

/// Single-line pop-up picker for optional per-window AI override (`Rewrite` / `Meetings`).
fn compact_window_ai_pin_row(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    window: FeatureWindow,
    id_salt: &str,
    actions: &mut Vec<UiAction>,
) {
    if !window.allows_ai_pin() {
        return;
    }
    let current_override = match window {
        FeatureWindow::Rewrite => view.settings.rewrite_ai_model_override.as_deref(),
        FeatureWindow::Meetings => view.settings.meetings_ai_model_override.as_deref(),
        _ => None,
    }
    .map(str::trim)
    .filter(|s| !s.is_empty());

    let shared_id = settings::resolved_builtin_model_id(view);
    let shared_short = short_builtin_name(shared_id);
    let selected_text = match current_override {
        Some(ov) => format!("Pin: {}", short_builtin_name(ov)),
        None => format!("Shared ({shared_short})"),
    };
    let tip = format!(
        "Uses Draftr's shared model ({shared_short}) by default, or pin a separate local model just for {} (0 MB idle GPU).",
        window.short_name()
    );
    let label = if current_override.is_some() {
        "AI model (Pinned)"
    } else {
        "AI model"
    };

    compact_control_row(ui, p, label, Some(&tip), 184.0, |ui| {
        let mut chosen: Option<Option<String>> = None;
        widgets::bounded_combo(ui, id_salt, &selected_text, Some(&tip), 184.0, |ui| {
            let is_shared = current_override.is_none();
            if ui
                .selectable_label(is_shared, format!("Use default ({shared_short})"))
                .clicked()
                && !is_shared
            {
                chosen = Some(None);
            }
            for entry in local_llm::LOCAL_LLM_CATALOG {
                let installed = view.installed_local_llm_ids.contains(entry.id);
                let is_cur = current_override == Some(entry.id);
                let name = short_builtin_name(entry.id);
                let row_lbl = if installed {
                    format!("Pin {name}")
                } else {
                    format!("{name} (not installed)")
                };
                ui.add_enabled_ui(installed, |ui| {
                    if ui.selectable_label(is_cur, row_lbl).clicked() && !is_cur {
                        chosen = Some(Some(entry.id.to_owned()));
                    }
                });
            }
        });
        if let Some(next_ov) = chosen {
            actions.push(match window {
                FeatureWindow::Rewrite => UiAction::SetRewriteAiModelOverride(next_ov),
                _ => UiAction::SetMeetingsAiModelOverride(next_ov),
            });
        }
    });
}

/// Compact single-row model selector for Prompt Lab `Writing model` / `Checking model`.
#[allow(clippy::too_many_arguments)]
fn compact_provider_model_row(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    label: &str,
    provider: PromptProvider,
    current_local: &str,
    is_judge: bool,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    if provider == PromptProvider::Local {
        let default_lbl = if crate::engine::uses_builtin_local_ai(view.settings) {
            "Active Built-in AI"
        } else {
            "Default Ollama"
        };
        let mut selected = current_local.to_owned();
        let display = if selected.is_empty() {
            default_lbl.to_owned()
        } else {
            selected.clone()
        };
        let mut changed = false;
        compact_control_row(ui, p, label, None, 174.0, |ui| {
            widgets::bounded_combo(ui, id, &display, Some(&display), 174.0, |ui| {
                if ui
                    .selectable_value(&mut selected, String::new(), default_lbl)
                    .changed()
                {
                    changed = true;
                }
                for m in view.models {
                    if ui.selectable_value(&mut selected, m.clone(), m).changed() {
                        changed = true;
                    }
                }
            });
        });
        if changed {
            actions.push(if is_judge {
                UiAction::SetJudgeLocalModel(selected)
            } else {
                UiAction::SetEngineLocalModel(selected)
            });
        }
    } else {
        let (current, presets): (&str, &[(&str, &str)]) = match provider {
            PromptProvider::Anthropic => (view.settings.claude_model.as_str(), CLAUDE_MODEL_PRESETS),
            PromptProvider::OpenAi => (view.settings.openai_model.as_str(), OPENAI_MODEL_PRESETS),
            PromptProvider::Gemini => (view.settings.gemini_model.as_str(), GEMINI_MODEL_PRESETS),
            PromptProvider::Local => return,
        };
        let display = presets
            .iter()
            .find_map(|&(mid, lbl)| (mid == current).then_some(lbl))
            .unwrap_or(current);
        let mut selected = current.to_owned();
        let mut changed = false;
        compact_control_row(ui, p, label, None, 174.0, |ui| {
            widgets::bounded_combo(ui, id, display, Some(display), 174.0, |ui| {
                for &(mid, lbl) in presets {
                    if ui
                        .selectable_value(&mut selected, mid.to_owned(), lbl)
                        .changed()
                    {
                        changed = true;
                    }
                }
            });
        });
        if changed {
            match provider {
                PromptProvider::Anthropic => {
                    actions.push(UiAction::SetClaudeModel(selected));
                    actions.push(UiAction::FlushClaudeModel);
                }
                PromptProvider::OpenAi => {
                    actions.push(UiAction::SetOpenAiModel(selected));
                    actions.push(UiAction::FlushOpenAiModel);
                }
                PromptProvider::Gemini => {
                    actions.push(UiAction::SetGeminiModel(selected));
                    actions.push(UiAction::FlushGeminiModel);
                }
                PromptProvider::Local => {}
            }
        }
    }
}

/// Compact single-row Toolbox file picker shared by `Prompt Lab > Coding` and `Scratchpad`.
fn compact_toolbox_file_row(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    settings_ui: &SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let raw = view.settings.toolbox_file_path.trim();
    let short_name = if raw.is_empty() {
        "No file".to_owned()
    } else {
        std::path::Path::new(raw)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(raw)
            .to_owned()
    };
    let status = if settings_ui.toolbox_stats.commands_count > 0 {
        format!(
            "{short_name} ({} cmds)",
            settings_ui.toolbox_stats.commands_count
        )
    } else {
        short_name
    };
    compact_control_row(
        ui,
        p,
        "Toolbox file",
        Some("Markdown/text cheat sheet of your plugins, skills, and slash commands."),
        208.0,
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if widgets::secondary_btn(ui, p, "Browse", true)
                .on_hover_text(&status)
                .clicked()
            {
                actions.push(UiAction::BrowseToolboxFile);
            }
            if widgets::ghost_btn(ui, p, "Starter", true)
                .on_hover_text("Create %APPDATA%\\Draftr\\toolbox.md and load it")
                .clicked()
            {
                actions.push(UiAction::CreateStarterToolboxFile);
            }
            if !raw.is_empty() && widgets::ghost_btn(ui, p, "Reload", true).clicked() {
                actions.push(UiAction::RefreshToolboxIndex);
            }
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn render_window_options_body(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    window: FeatureWindow,
    state: &mut FeatureOptionsUiState,
    settings_ui: &mut SettingsUiState,
    meeting_include_system_audio: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    match window {
        FeatureWindow::Home => {
            let sel_idx = HomeOptionsTab::ALL
                .iter()
                .position(|&t| t == state.home_tab)
                .unwrap_or(0);
            let home_labels = HomeOptionsTab::ALL.map(HomeOptionsTab::label);
            let seg = widgets::segmented(
                ui,
                p,
                "home_options_seg",
                &home_labels,
                None,
                sel_idx,
                true,
                true,
            );
            if let Some(idx) = seg.clicked {
                state.home_tab = HomeOptionsTab::ALL[idx];
            }
            ui.add_space(6.0);

            match state.home_tab {
                HomeOptionsTab::Capture => {
                    compact_group(ui, p, None, |ui| {
                        let hk_label = if view.hotkey_display.is_empty() {
                            if cfg!(target_os = "macos") {
                                "Right Option"
                            } else {
                                "Right Ctrl"
                            }
                        } else {
                            view.hotkey_display
                        };
                        compact_control_row(
                            ui,
                            p,
                            "Dictate key",
                            Some(if cfg!(windows) && view.settings.smart_taps { "Double tap to start or hold to talk." } else { "Hold to talk or tap hands-free. Local speech only." }),
                            152.0,
                            |ui| {
                                let resp = widgets::shortcut_well(
                                    ui,
                                    p,
                                    hk_label,
                                    widgets::KeycapStyle::STANDARD,
                                    Some(150.0),
                                )
                                .on_hover_text("Click to change Dictate & Paste hotkey");
                                if resp.clicked() {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(Id::new("hotkey_modal_opener_id"), resp.id);
                                    });
                                    actions.push(UiAction::OpenHotkeyPicker);
                                }
                            },
                        );
                        compact_divider(ui, p);
                        settings::smart_taps_row(ui, p, view, actions);
                        let clean_lbl = view
                            .settings
                            .clean_hotkey
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map_or_else(|| "Not set".to_owned(), winput::hotkey_label);
                        compact_control_row(
                            ui,
                            p,
                            "Clean & Paste key",
                            Some("Hold or tap hands-free with automatic local AI cleanup."),
                            152.0,
                            |ui| {
                                let resp = widgets::shortcut_well(
                                    ui,
                                    p,
                                    &clean_lbl,
                                    widgets::KeycapStyle::STANDARD,
                                    Some(150.0),
                                )
                                .on_hover_text("Click to change Dictate, Clean & Paste hotkey");
                                if resp.clicked() {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(Id::new("hotkey_modal_opener_id"), resp.id);
                                    });
                                    actions.push(UiAction::OpenCleanHotkeyPicker);
                                }
                            },
                        );
                        if !view.settings.dictation_only {
                            compact_divider(ui, p);
                            compact_control_row(
                                ui,
                                p,
                                "After dictation",
                                Some("Where completed text is delivered."),
                                156.0,
                                |ui| {
                                    let mut dest = view.settings.destination;
                                    let sel_lbl = dest.label();
                                    let opts = [
                                        (Destination::LastApp, Destination::LastApp.label()),
                                        (Destination::Workspace, Destination::Workspace.label()),
                                    ];
                                    if widgets::styled_combo(
                                        ui,
                                        "home_opts_dest",
                                        &mut dest,
                                        sel_lbl,
                                        154.0,
                                        &opts,
                                    ) {
                                        actions.push(UiAction::SetDestination(dest));
                                    }
                                },
                            );
                        }
                    });
                    ui.add_space(5.0);
                    compact_group(ui, p, None, |ui| {
                        let mut quiet = view.settings.quiet_mode;
                        if compact_toggle_row(
                            ui,
                            p,
                            "Quiet / whisper mode",
                            Some("Boosts soft speech and lowers the silence threshold."),
                            &mut quiet,
                        )
                        .0
                        {
                            actions.push(UiAction::SetQuietMode(quiet));
                        }
                        compact_divider(ui, p);
                        let mut live = view.settings.live_preview;
                        if compact_toggle_row(
                            ui,
                            p,
                            "Live word preview",
                            Some("Show partial words inside Draftr while speaking."),
                            &mut live,
                        )
                        .0
                        {
                            actions.push(UiAction::SetLivePreview(live));
                        }
                        compact_divider(ui, p);
                        let mut restore_cb = view.settings.restore_clipboard;
                        if compact_toggle_row(
                            ui,
                            p,
                            "Restore clipboard",
                            Some("Put your previous clipboard contents back after pasting."),
                            &mut restore_cb,
                        )
                        .0
                        {
                            actions.push(UiAction::SetRestoreClipboard(restore_cb));
                        }
                        compact_divider(ui, p);
                        let mut stacked = view.settings.stacked_messages;
                        if compact_toggle_row(
                            ui,
                            p,
                            "Stacked queue",
                            Some(
                                "Start a new dictation while the previous clip finishes pasting in order.",
                            ),
                            &mut stacked,
                        )
                        .0
                        {
                            actions.push(UiAction::SetStackedMessages(stacked));
                        }
                        compact_divider(ui, p);
                        // Merged Sound cues + Sound pack into one pop-up button
                        let sound_label = if !view.settings.sounds {
                            "Off"
                        } else {
                            let saved = view.settings.sound_pack.trim();
                            settings::SOUND_PACK_OPTIONS
                                .iter()
                                .find(|&&(id, _)| id.eq_ignore_ascii_case(saved))
                                .map_or("Default", |&(_, lbl)| lbl)
                        };
                        compact_control_row(
                            ui,
                            p,
                            "Sound cues",
                            Some("Chimes when recording starts and stops."),
                            156.0,
                            |ui| {
                                let mut picked: Option<Option<&'static str>> = None;
                                widgets::bounded_combo(
                                    ui,
                                    "home_opts_sound",
                                    sound_label,
                                    Some("Choose chime style or Off"),
                                    154.0,
                                    |ui| {
                                        if ui
                                            .selectable_label(!view.settings.sounds, "Off")
                                            .clicked()
                                            && view.settings.sounds
                                        {
                                            picked = Some(None);
                                        }
                                        for &(pack_id, pack_lbl) in settings::SOUND_PACK_OPTIONS {
                                            let is_cur = view.settings.sounds
                                                && view
                                                    .settings
                                                    .sound_pack
                                                    .eq_ignore_ascii_case(pack_id);
                                            if ui.selectable_label(is_cur, pack_lbl).clicked()
                                                && !is_cur
                                            {
                                                picked = Some(Some(pack_id));
                                            }
                                        }
                                    },
                                );
                                if let Some(choice) = picked {
                                    match choice {
                                        None => actions.push(UiAction::SetSounds(false)),
                                        Some(pack) => {
                                            if !view.settings.sounds {
                                                actions.push(UiAction::SetSounds(true));
                                            }
                                            actions.push(UiAction::SetSoundPack(pack.to_owned()));
                                        }
                                    }
                                }
                            },
                        );
                        compact_divider(ui, p);
                        // Merged Pause media + Auto-resume into one pop-up button
                        let mut media_mode: u8 = if !view.settings.auto_pause_media {
                            0
                        } else if view.settings.auto_resume_media {
                            1
                        } else {
                            2
                        };
                        let media_opts = [
                            (0u8, "Off"),
                            (1u8, "Pause & resume"),
                            (2u8, "Pause only"),
                        ];
                        let media_lbl = media_opts[usize::from(media_mode)].1;
                        compact_control_row(
                            ui,
                            p,
                            "Pause media",
                            Some("Pause background audio or video while dictating."),
                            156.0,
                            |ui| {
                                if widgets::styled_combo(
                                    ui,
                                    "home_opts_media",
                                    &mut media_mode,
                                    media_lbl,
                                    154.0,
                                    &media_opts,
                                ) {
                                    match media_mode {
                                        0 => actions.push(UiAction::SetAutoPauseMedia(false)),
                                        1 => {
                                            actions.push(UiAction::SetAutoPauseMedia(true));
                                            actions.push(UiAction::SetAutoResumeMedia(true));
                                        }
                                        _ => {
                                            actions.push(UiAction::SetAutoPauseMedia(true));
                                            actions.push(UiAction::SetAutoResumeMedia(false));
                                        }
                                    }
                                }
                            },
                        );
                    });
                }
                HomeOptionsTab::ToneStyle => {
                    compact_group(ui, p, None, |ui| {
                        let mut cleanup = view.settings.cleanup;
                        if compact_toggle_row(
                            ui,
                            p,
                            "In-app AI cleanup",
                            Some(
                                "Cleans up text dictated inside Draftr. Global hotkeys use their own cleanup settings.",
                            ),
                            &mut cleanup,
                        )
                        .0
                        {
                            actions.push(UiAction::SetCleanup(cleanup));
                        }
                        compact_divider(ui, p);
                        compact_control_row(
                            ui,
                            p,
                            "AI rewording",
                            Some(
                                "Keep preserves phrasing; Tighten trims filler without inventing meaning.",
                            ),
                            156.0,
                            |ui| {
                                let sel = usize::from(view.settings.style == Style::Tighten);
                                let res = widgets::segmented(
                                    ui,
                                    p,
                                    "home_opts_reword",
                                    &["Keep", "Tighten"],
                                    None,
                                    sel,
                                    true,
                                    true,
                                );
                                if let Some(idx) = res.clicked.filter(|&i| i != sel) {
                                    actions.push(UiAction::SetStyle(if idx == 1 {
                                        Style::Tighten
                                    } else {
                                        Style::Clean
                                    }));
                                }
                            },
                        );
                    });
                    ui.add_space(5.0);
                    let category = settings_ui.style_ui.selected_category;
                    let cfg = view.style_profile.config_for(category);
                    compact_group(ui, p, None, |ui| {
                        compact_control_row(
                            ui,
                            p,
                            "App context",
                            Some("Choose which category of apps this tone preset applies to."),
                            156.0,
                            |ui| {
                                let mut cat = category;
                                let sel_lbl = cat.short_label();
                                let cat_opts: Vec<(StyleCategory, &str)> = StyleCategory::ALL
                                    .iter()
                                    .map(|&c| (c, c.short_label()))
                                    .collect();
                                if widgets::styled_combo(
                                    ui,
                                    "home_opts_style_cat",
                                    &mut cat,
                                    sel_lbl,
                                    154.0,
                                    &cat_opts,
                                ) {
                                    settings_ui.style_ui.select_category(cat);
                                }
                            },
                        );
                        compact_divider(ui, p);
                        compact_control_row(
                            ui,
                            p,
                            "Tone preset",
                            Some(
                                "Sets capitalization, punctuation, and polish level for this app category.",
                            ),
                            156.0,
                            |ui| {
                                let mut lvl = cfg.level;
                                let sel_lbl = lvl.label();
                                let lvl_opts: Vec<(StyleLevel, &str)> = StyleLevel::ALL
                                    .iter()
                                    .map(|&l| (l, l.label()))
                                    .collect();
                                if widgets::styled_combo(
                                    ui,
                                    "home_opts_style_lvl",
                                    &mut lvl,
                                    sel_lbl,
                                    154.0,
                                    &lvl_opts,
                                ) {
                                    actions.push(UiAction::StyleSetLevel {
                                        category,
                                        level: lvl,
                                    });
                                }
                            },
                        );
                        compact_divider(ui, p);
                        compact_control_row(
                            ui,
                            p,
                            "Formatting",
                            Some("Fine-tune capitalization, trailing period, and contractions."),
                            184.0,
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let mut low = cfg.lowercase_start;
                                let mut drop_p = cfg.drop_trailing_period;
                                let mut contr = cfg.keep_contractions;
                                let mut dirty = false;
                                if settings::pill_toggle_btn(ui, p, "aa", low)
                                    .on_hover_text("Start sentences lowercase")
                                    .clicked()
                                {
                                    low = !low;
                                    dirty = true;
                                }
                                if settings::pill_toggle_btn(ui, p, "No .", drop_p)
                                    .on_hover_text("Drop trailing period")
                                    .clicked()
                                {
                                    drop_p = !drop_p;
                                    dirty = true;
                                }
                                if settings::pill_toggle_btn(ui, p, "Don't", contr)
                                    .on_hover_text("Keep natural contractions")
                                    .clicked()
                                {
                                    contr = !contr;
                                    dirty = true;
                                }
                                if dirty {
                                    actions.push(UiAction::StyleSetFlags {
                                        category,
                                        lowercase_start: low,
                                        drop_trailing_period: drop_p,
                                        keep_contractions: contr,
                                    });
                                }
                            },
                        );
                        if !view.settings.dictation_only {
                            compact_divider(ui, p);
                            compact_control_row(
                                ui,
                                p,
                                "App rules & samples",
                                Some("Compare 5 live AI rewrites and per-app tone exceptions."),
                                156.0,
                                |ui| {
                                    if widgets::ghost_btn(ui, p, "Open Style Studio...", true)
                                        .clicked()
                                    {
                                        state.close_all();
                                        actions.push(UiAction::GoPage(Page::Style));
                                    }
                                },
                            );
                        }
                    });
                }
                HomeOptionsTab::LanternScreen => {
                    compact_group(ui, p, None, |ui| {
                        let mut floating = view.settings.floating_card;
                        let (fl_chg, fl_resp) = compact_toggle_row(
                            ui,
                            p,
                            "Floating card",
                            Some(
                                "Show the floating Lantern card while recording. Drag six dots to move.",
                            ),
                            &mut floating,
                        );
                        view.tour_registry.track("settings.floating_card", &fl_resp);
                        if fl_chg {
                            actions.push(UiAction::SetFloatingCard(floating));
                        }
                        compact_divider(ui, p);
                        let mut dodge = view.settings.lantern_dodge;
                        let (dg_chg, dg_resp) = compact_toggle_row(
                            ui,
                            p,
                            "Classic dodge",
                            Some("Move Lantern aside from your cursor and return automatically."),
                            &mut dodge,
                        );
                        view.tour_registry.track("settings.lantern_dodge", &dg_resp);
                        if dg_chg {
                            actions.push(UiAction::SetLanternDodge(dodge));
                        }
                        compact_divider(ui, p);
                        let cur_style = view.settings.lantern_style;
                        let animated = crate::lantern::animations_enabled();
                        let now_t = ui.input(|i| i.time);
                        let dt = if state.lantern_preview_t > 0.0 {
                            (now_t - state.lantern_preview_t).clamp(0.0, 0.05) as f32
                        } else {
                            0.016
                        };
                        state.lantern_preview_t = now_t;
                        let energy = (0.35 + 0.55 * (0.5 + 0.5 * (now_t * 11.0).sin() as f32))
                            .clamp(0.0, 1.0);
                        state.lantern_preview.step(cur_style, energy, dt, animated);
                        if animated && crate::ui::main_window_visible(ui.ctx()) {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(33));
                        }
                        let pal = VoicePalette::from_theme(p);
                        compact_control_row(
                            ui,
                            p,
                            "Voice animation",
                            Some(cur_style.description()),
                            176.0,
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                                let anim_a11y = format!(
                                    "Voice animation preview: {} (click to cycle)",
                                    cur_style.label()
                                );
                                resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        &anim_a11y,
                                    )
                                });
                                state.lantern_preview.draw(
                                    ui.painter(),
                                    rect.center(),
                                    24.0,
                                    cur_style,
                                    energy,
                                    now_t as f32,
                                    animated,
                                    &pal,
                                );
                                if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Click to step to next style")
                                    .clicked()
                                {
                                    actions.push(UiAction::StepLanternStyle(1));
                                }
                                let mut selected = cur_style;
                                let opts: Vec<(LanternStyle, &str)> = LanternStyle::ALL
                                    .into_iter()
                                    .map(|s| (s, s.label()))
                                    .collect();
                                if widgets::styled_combo(
                                    ui,
                                    "home_opts_lantern_style",
                                    &mut selected,
                                    cur_style.label(),
                                    144.0,
                                    &opts,
                                ) {
                                    actions.push(UiAction::SetLanternStyle(selected));
                                }
                            },
                        );
                    });
                    if !view.settings.dictation_only {
                        ui.add_space(5.0);
                        compact_group(ui, p, Some("SCREEN ASSISTANT"), |ui| {
                            compact_control_row(
                                ui,
                                p,
                                "Assistant key",
                                Some(
                                    "Captures once on press, answers out loud, leaves clipboard alone.",
                                ),
                                156.0,
                                |ui| {
                                    if let Some(next_hk) = settings::render_secondary_hotkey_combo(
                                        ui,
                                        "home_opts_asst_hk",
                                        view.settings.assistant_hotkey,
                                        |hk| {
                                            settings::secondary_hotkey_conflict_label(
                                                hk,
                                                view.settings,
                                                crate::settings_bridge::HotkeySlot::ScreenAssistant,
                                            )
                                        },
                                    ) {
                                        actions.push(UiAction::SetAssistantHotkey(next_hk));
                                    }
                                },
                            );
                            compact_divider(ui, p);
                            compact_control_row(
                                ui,
                                p,
                                "Capture scope",
                                Some("What Screen Assistant inspects when pressed."),
                                156.0,
                                |ui| {
                                    let mut full = view.settings.assistant_capture_full_screen;
                                    let opts = [(false, "Active window"), (true, "Full monitor")];
                                    let lbl = if full {
                                        "Full monitor"
                                    } else {
                                        "Active window"
                                    };
                                    if widgets::styled_combo(
                                        ui,
                                        "home_opts_asst_scope",
                                        &mut full,
                                        lbl,
                                        154.0,
                                        &opts,
                                    ) {
                                        actions.push(UiAction::SetAssistantCaptureFullScreen(full));
                                    }
                                },
                            );
                            compact_divider(ui, p);
                            let delay_resp = compact_control_row(
                                ui,
                                p,
                                "Hide & voice",
                                Some("Delay after speech ends before Lantern hides."),
                                176.0,
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let mut secs =
                                        view.settings.assistant_lantern_seconds.clamp(1, 5);
                                    let opts = [
                                        (1, "1s"),
                                        (2, "2s"),
                                        (3, "3s"),
                                        (4, "4s"),
                                        (5, "5s"),
                                    ];
                                    let lbl = opts[usize::from(secs - 1)].1;
                                    if widgets::styled_combo(
                                        ui,
                                        "home_opts_asst_hide",
                                        &mut secs,
                                        lbl,
                                        64.0,
                                        &opts,
                                    ) {
                                        actions.push(UiAction::SetAssistantLanternSeconds(secs));
                                    }
                                    if widgets::ghost_btn(ui, p, "Voice & AI...", true).clicked() {
                                        state.close_all();
                                        actions.push(UiAction::OpenScreenAssistantSettings);
                                    }
                                },
                            );
                            view.tour_registry
                                .track("settings.reply_delay", &delay_resp);
                        });
                    }
                }
            }
        }
        FeatureWindow::Rewrite => {
            compact_group(ui, p, None, |ui| {
                compact_control_row(
                    ui,
                    p,
                    "Command Mode key",
                    Some("Highlight text in any app, press this key, and speak an edit."),
                    162.0,
                    |ui| {
                        if let Some(next_hk) = settings::render_secondary_hotkey_combo(
                            ui,
                            "rewrite_options_command_hotkey",
                            view.settings.command_hotkey,
                            |hk| {
                                settings::secondary_hotkey_conflict_label(
                                    hk,
                                    view.settings,
                                    crate::settings_bridge::HotkeySlot::CommandMode,
                                )
                            },
                        ) {
                            actions.push(UiAction::SetCommandHotkey(next_hk));
                        }
                    },
                );
                compact_divider(ui, p);
                compact_control_row(
                    ui,
                    p,
                    "Default rewording",
                    Some("Keep preserves phrasing; Tighten trims filler without inventing meaning."),
                    156.0,
                    |ui| {
                        let sel = usize::from(view.settings.style == Style::Tighten);
                        let res = widgets::segmented(
                            ui,
                            p,
                            "rewrite_opts_reword",
                            &["Keep", "Tighten"],
                            None,
                            sel,
                            true,
                            true,
                        );
                        if let Some(idx) = res.clicked.filter(|&i| i != sel) {
                            actions.push(UiAction::SetStyle(if idx == 1 {
                                Style::Tighten
                            } else {
                                Style::Clean
                            }));
                        }
                    },
                );
                compact_divider(ui, p);
                compact_window_ai_pin_row(
                    ui,
                    p,
                    view,
                    FeatureWindow::Rewrite,
                    "rewrite_opts_ai_pin",
                    actions,
                );
            });
        }
        FeatureWindow::PromptLab => {
            let sel_idx = LabOptionsTab::ALL
                .iter()
                .position(|&t| t == state.lab_tab)
                .unwrap_or(0);
            let lab_labels = LabOptionsTab::ALL.map(LabOptionsTab::label);
            let seg = widgets::segmented(
                ui,
                p,
                "lab_options_seg",
                &lab_labels,
                None,
                sel_idx,
                true,
                true,
            );
            if let Some(idx) = seg.clicked {
                state.lab_tab = LabOptionsTab::ALL[idx];
            }
            ui.add_space(6.0);

            match state.lab_tab {
                LabOptionsTab::AiCloud => {
                    let provider_opts: Vec<(PromptProvider, &str)> = PromptProvider::ALL
                        .iter()
                        .map(|&prov| (prov, prov.label()))
                        .collect();
                    compact_group(ui, p, None, |ui| {
                        compact_control_row(
                            ui,
                            p,
                            "Prompt target",
                            Some("Tailor engineered prompts for coding agents or general AI."),
                            174.0,
                            |ui| {
                                let mut target = view.settings.prompt_target;
                                let sel_lbl = target.label();
                                let opts = [
                                    (PromptTarget::Auto, PromptTarget::Auto.label()),
                                    (PromptTarget::ClaudeCode, PromptTarget::ClaudeCode.label()),
                                    (PromptTarget::General, PromptTarget::General.label()),
                                ];
                                if widgets::styled_combo(
                                    ui,
                                    "lab_opts_target",
                                    &mut target,
                                    sel_lbl,
                                    172.0,
                                    &opts,
                                ) {
                                    actions.push(UiAction::SetPromptTarget(target));
                                }
                            },
                        );
                        compact_divider(ui, p);
                        compact_control_row(
                            ui,
                            p,
                            "Writing AI",
                            Some("Provider that drafts and rewrites prompts."),
                            174.0,
                            |ui| {
                                let mut prov = view.settings.prompt_engine;
                                let sel_lbl = prov.label();
                                if widgets::styled_combo(
                                    ui,
                                    "lab_opts_engine",
                                    &mut prov,
                                    sel_lbl,
                                    172.0,
                                    &provider_opts,
                                ) {
                                    actions.push(UiAction::SetPromptEngine(prov));
                                }
                            },
                        );
                        compact_provider_model_row(
                            ui,
                            p,
                            "lab_opts_engine_model",
                            "Writing model",
                            view.settings.prompt_engine,
                            &view.settings.engine_local_model,
                            false,
                            view,
                            actions,
                        );
                        compact_divider(ui, p);
                        compact_control_row(
                            ui,
                            p,
                            "Checking AI",
                            Some("Provider that scores drafts and highlights gaps."),
                            174.0,
                            |ui| {
                                let mut prov = view.settings.prompt_judge;
                                let sel_lbl = prov.label();
                                if widgets::styled_combo(
                                    ui,
                                    "lab_opts_judge",
                                    &mut prov,
                                    sel_lbl,
                                    172.0,
                                    &provider_opts,
                                ) {
                                    actions.push(UiAction::SetPromptJudge(prov));
                                }
                            },
                        );
                        compact_provider_model_row(
                            ui,
                            p,
                            "lab_opts_judge_model",
                            "Checking model",
                            view.settings.prompt_judge,
                            &view.settings.judge_local_model,
                            true,
                            view,
                            actions,
                        );
                    });
                    ui.add_space(5.0);
                    compact_group(ui, p, None, |ui| {
                        let mut cloud = view.settings.cloud_enabled;
                        if compact_toggle_row(
                            ui,
                            p,
                            "Allow paid cloud APIs",
                            Some(
                                "Permit Anthropic, OpenAI, Gemini & ElevenLabs requests when selected.",
                            ),
                            &mut cloud,
                        )
                        .0
                        {
                            actions.push(UiAction::SetCloudEnabled(cloud));
                        }
                        compact_divider(ui, p);
                        let (a, o, g) = view.api_keys_present;
                        let set_count = usize::from(a)
                            + usize::from(o)
                            + usize::from(g)
                            + usize::from(view.elevenlabs_key_present);
                        let key_lbl = format!("{set_count}/4 set");
                        compact_control_row(
                            ui,
                            p,
                            "Env API keys",
                            Some(
                                "Stored in Windows user environment variables, never in settings files.",
                            ),
                            174.0,
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                widgets::badge(
                                    ui,
                                    p,
                                    &key_lbl,
                                    if set_count > 0 { Some(p.green) } else { None },
                                );
                                if widgets::ghost_btn(ui, p, "Manage keys...", true).clicked() {
                                    state.close_all();
                                    actions.push(UiAction::OpenSettingsSection(
                                        SettingsSection::PromptLab,
                                    ));
                                }
                            },
                        );
                    });
                }
                LabOptionsTab::Coding => {
                    compact_group(ui, p, None, |ui| {
                        let mut vibe = view.settings.vibe_coding_enabled;
                        if compact_toggle_row(
                            ui,
                            p,
                            "Vibe Coding (@file)",
                            Some(
                                "Formats spoken filenames and identifier casing in code editors (0 MB VRAM).",
                            ),
                            &mut vibe,
                        )
                        .0
                        {
                            actions.push(UiAction::SetVibeCodingEnabled(vibe));
                        }
                        compact_divider(ui, p);
                        let root_count = view.settings.vibe_coding_roots.len();
                        let root_lbl = if root_count == 0 {
                            "0 folders".to_owned()
                        } else if root_count == 1 {
                            "1 folder".to_owned()
                        } else {
                            format!("{root_count} folders")
                        };
                        compact_control_row(
                            ui,
                            p,
                            "Workspaces",
                            Some("Project folders indexed for @file and symbol matching."),
                            184.0,
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let mut remove_idx: Option<usize> = None;
                                widgets::bounded_combo(
                                    ui,
                                    "lab_opts_vibe_roots",
                                    &root_lbl,
                                    Some("Click an indexed folder to remove it"),
                                    86.0,
                                    |ui| {
                                        if view.settings.vibe_coding_roots.is_empty() {
                                            ui.label(
                                                RichText::new("No folders added")
                                                    .size(11.5)
                                                    .color(p.muted),
                                            );
                                        } else {
                                            for (idx, r) in
                                                view.settings.vibe_coding_roots.iter().enumerate()
                                            {
                                                if ui
                                                    .selectable_label(false, format!("Remove: {r}"))
                                                    .clicked()
                                                {
                                                    remove_idx = Some(idx);
                                                }
                                            }
                                        }
                                    },
                                );
                                if let Some(idx) = remove_idx {
                                    actions.push(UiAction::RemoveVibeCodingRoot(idx));
                                }
                                if widgets::secondary_btn(ui, p, "Add", true).clicked() {
                                    actions.push(UiAction::BrowseVibeCodingRoot);
                                }
                                if widgets::ghost_btn(ui, p, "Index", root_count > 0).clicked() {
                                    actions.push(UiAction::RefreshVibeIndex);
                                }
                            },
                        );
                    });
                    ui.add_space(5.0);
                    compact_group(ui, p, None, |ui| {
                        let mut tb = view.settings.toolbox_enabled;
                        if compact_toggle_row(
                            ui,
                            p,
                            "Toolbox commands",
                            Some(
                                "Adds your plugins/skills cheat sheet to Prompt Lab & coding cleanup.",
                            ),
                            &mut tb,
                        )
                        .0
                        {
                            actions.push(UiAction::SetToolboxEnabled(tb));
                        }
                        compact_divider(ui, p);
                        compact_toolbox_file_row(ui, p, view, settings_ui, actions);
                    });
                }
            }
        }
        FeatureWindow::Meetings => {
            compact_group(ui, p, None, |ui| {
                let mut detect = view.settings.call_auto_detect;
                let detect_lbl = if let Some(call) = view.active_call {
                    format!("Call Auto-Detect ({})", call.app_name)
                } else {
                    "Call Auto-Detect".to_owned()
                };
                let (cd_chg, cd_resp) = compact_toggle_row(
                    ui,
                    p,
                    &detect_lbl,
                    Some(
                        "5s read-only WASAPI check for Zoom, Teams, Meet & Discord. Never records until you click Record.",
                    ),
                    &mut detect,
                );
                view.tour_registry.track("settings.calls", &cd_resp);
                if cd_chg {
                    actions.push(UiAction::SetCallAutoDetect(detect));
                }
                compact_divider(ui, p);
                let mut sys_audio = *meeting_include_system_audio;
                if compact_toggle_row(
                    ui,
                    p,
                    "System audio default",
                    Some("Record both your microphone and remote call audio locally with zero bots."),
                    &mut sys_audio,
                )
                .0
                {
                    *meeting_include_system_audio = sys_audio;
                    actions.push(UiAction::MeetingToggleSystemAudio(sys_audio));
                }
                compact_divider(ui, p);
                compact_window_ai_pin_row(
                    ui,
                    p,
                    view,
                    FeatureWindow::Meetings,
                    "meetings_opts_ai_pin",
                    actions,
                );
            });
        }
        FeatureWindow::Scratchpad => {
            compact_group(ui, p, None, |ui| {
                let mut cleanup = view.settings.cleanup;
                if compact_toggle_row(
                    ui,
                    p,
                    "Voice AI cleanup",
                    Some("Automatically clean up speech dictated into Scratchpad notes."),
                    &mut cleanup,
                )
                .0
                {
                    actions.push(UiAction::SetCleanup(cleanup));
                }
                compact_divider(ui, p);
                let mut tb = view.settings.toolbox_enabled;
                if compact_toggle_row(
                    ui,
                    p,
                    "Toolbox commands",
                    Some("Expand spoken slash commands using your Toolbox cheat sheet."),
                    &mut tb,
                )
                .0
                {
                    actions.push(UiAction::SetToolboxEnabled(tb));
                }
                compact_divider(ui, p);
                compact_toolbox_file_row(ui, p, view, settings_ui, actions);
            });
        }
        FeatureWindow::Tasks => {
            let completed_manual = view.tasks_store.tasks.iter().filter(|t| t.done).count();
            compact_group(ui, p, None, |ui| {
                let mut cleanup = view.settings.cleanup;
                if compact_toggle_row(
                    ui,
                    p,
                    "Voice AI cleanup",
                    Some("Clean up quick tasks added by voice inside Draftr."),
                    &mut cleanup,
                )
                .0
                {
                    actions.push(UiAction::SetCleanup(cleanup));
                }
                compact_divider(ui, p);
                let lbl = if completed_manual > 0 {
                    format!("Clear ({completed_manual})")
                } else {
                    "None completed".to_owned()
                };
                compact_control_row(
                    ui,
                    p,
                    "Completed manual",
                    Some(
                        "Removes finished manual todos while keeping Meeting and Scratchpad checkboxes.",
                    ),
                    140.0,
                    |ui| {
                        if widgets::secondary_btn(ui, p, &lbl, completed_manual > 0).clicked() {
                            actions.push(UiAction::TasksClearCompleted);
                        }
                    },
                );
            });
        }
        FeatureWindow::Dictionary => {
            compact_group(ui, p, None, |ui| {
                let mut auto_learn = view.settings.auto_learn_edits;
                if compact_toggle_row(
                    ui,
                    p,
                    "Auto-learn edits",
                    Some(
                        "Read-only post-paste check proposes recurring corrections (skips password fields).",
                    ),
                    &mut auto_learn,
                )
                .0
                {
                    actions.push(UiAction::SetAutoLearnEdits(auto_learn));
                }
                compact_divider(ui, p);
                let pending = view.dictionary.suggestions.len();
                let badge_lbl = if pending == 0 {
                    "0 pending".to_owned()
                } else {
                    format!("{pending} ready above")
                };
                compact_control_row(
                    ui,
                    p,
                    "Suggestions",
                    Some("Review pending auto-learned words at the top of Dictionary."),
                    140.0,
                    |ui| {
                        widgets::badge(
                            ui,
                            p,
                            &badge_lbl,
                            if pending > 0 { Some(p.accent) } else { None },
                        );
                    },
                );
            });
        }
        FeatureWindow::Insights => {
            compact_group(ui, p, None, |ui| {
                if !view.settings.dictation_only {
                    compact_control_row(
                        ui,
                        p,
                        "Per-app tone rules",
                        Some("Manage custom tone overrides for specific Windows apps."),
                        144.0,
                        |ui| {
                            if widgets::secondary_btn(ui, p, "Open Style...", true).clicked() {
                                state.close_all();
                                actions.push(UiAction::GoPage(Page::Style));
                            }
                        },
                    );
                    compact_divider(ui, p);
                }
                compact_control_row(
                    ui,
                    p,
                    "Insights share card",
                    Some("Export a local 800x450 PNG summary of your speaking stats."),
                    144.0,
                    |ui| {
                        if widgets::secondary_btn(ui, p, "Export PNG", true).clicked() {
                            actions.push(UiAction::InsightsExportCardPng);
                        }
                    },
                );
                compact_divider(ui, p);
                let can_clear = !view.history.is_empty()
                    && view.snap.phase == crate::engine::Phase::Idle
                    && view.stacked_in_flight == 0
                    && !view.file_import.active;
                if !can_clear {
                    state.confirm_clear_history = false;
                }
                compact_control_row(
                    ui,
                    p,
                    "Dictation history",
                    Some(
                        "Clears history and Voice Profile stats. Drafts, Scratchpad & Meetings stay safe.",
                    ),
                    150.0,
                    |ui| {
                        if state.confirm_clear_history {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                                state.confirm_clear_history = false;
                            }
                            if widgets::danger_btn(ui, p, "Confirm", can_clear).clicked() {
                                state.confirm_clear_history = false;
                                actions.push(UiAction::ClearHistory);
                            }
                        } else if widgets::secondary_btn(ui, p, "Clear history", can_clear)
                            .clicked()
                        {
                            state.confirm_clear_history = true;
                        }
                    },
                );
            });
        }
    }
}

fn render_engine_quick_switcher_body(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    window: FeatureWindow,
    actions: &mut Vec<UiAction>,
) {
    let speech_name = settings::active_speech_short_label(view);
    let shared_id = settings::resolved_builtin_model_id(view);
    let shared_short = short_builtin_name(shared_id);

    compact_group(ui, p, None, |ui| {
        // 1. Shared Microphone
        let mut selected = view.settings.microphone.clone();
        let current_label = if selected.is_empty() {
            "Default mic".to_owned()
        } else {
            selected.clone()
        };
        let mut mic_changed = false;
        compact_control_row(
            ui,
            p,
            "Microphone",
            Some("Shared across dictation and Meetings."),
            232.0,
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                widgets::bounded_combo(
                    ui,
                    "quick_engine_mic",
                    &current_label,
                    Some(&current_label),
                    122.0,
                    |ui| {
                        if ui
                            .selectable_value(&mut selected, String::new(), DEFAULT_MIC_LABEL)
                            .changed()
                        {
                            mic_changed = true;
                        }
                        for mic in view.mics {
                            if mic.is_empty() {
                                continue;
                            }
                            if ui.selectable_value(&mut selected, mic.clone(), mic).changed() {
                                mic_changed = true;
                            }
                        }
                    },
                );
                if widgets::secondary_btn(ui, p, "Scan", true)
                    .on_hover_text("Refresh Windows audio devices")
                    .clicked()
                {
                    actions.push(UiAction::RefreshMics);
                }
                if widgets::ghost_btn(ui, p, "Test", true)
                    .on_hover_text("Calibrate microphone level")
                    .clicked()
                {
                    actions.push(UiAction::CloseEnginePopover);
                    actions.push(UiAction::MicQuizOpen);
                }
            },
        );
        if mic_changed {
            actions.push(UiAction::SetMicrophone(selected));
        }

        compact_divider(ui, p);

        // 2. Shared Speech engine
        compact_control_row(
            ui,
            p,
            "Speech engine",
            Some("Runs locally for dictation and Meetings."),
            184.0,
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                widgets::badge(ui, p, speech_name, Some(p.green));
                if widgets::ghost_btn(ui, p, "Models...", true).clicked() {
                    actions.push(UiAction::CloseEnginePopover);
                    actions.push(UiAction::OpenSettingsSection(SettingsSection::VoiceAi));
                }
            },
        );

        compact_divider(ui, p);

        // 3. Shared Built-in Local AI (single pop-up button + optional Unload GPU)
        let shared_ai_display = if view.settings.local_ai_backend == LocalAiBackend::Ollama {
            let m = view.settings.local_model.trim();
            if m.is_empty() {
                "Ollama".to_owned()
            } else {
                format!("Ollama: {m}")
            }
        } else {
            shared_short.clone()
        };
        let ai_right_w = if view.local_llm_status.running {
            210.0
        } else {
            184.0
        };
        let combo_w = if view.local_llm_status.running {
            136.0
        } else {
            184.0
        };
        compact_control_row(
            ui,
            p,
            "Shared AI",
            Some("Shared Built-in Local AI model (unloads to 0 MB GPU VRAM when idle)."),
            ai_right_w,
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let mut picked_id: Option<String> = None;
                widgets::bounded_combo(
                    ui,
                    "quick_engine_shared_ai",
                    &shared_ai_display,
                    Some(&shared_ai_display),
                    combo_w,
                    |ui| {
                        for entry in local_llm::LOCAL_LLM_CATALOG {
                            let installed = view.installed_local_llm_ids.contains(entry.id);
                            let active = view.settings.local_ai_backend != LocalAiBackend::Ollama
                                && shared_id == entry.id;
                            let name = short_builtin_name(entry.id);
                            let lbl = if installed {
                                name
                            } else {
                                format!("{name} (install in Prefs)")
                            };
                            ui.add_enabled_ui(installed, |ui| {
                                if ui.selectable_label(active, lbl).clicked() && !active {
                                    picked_id = Some(entry.id.to_owned());
                                }
                            });
                        }
                    },
                );
                if let Some(model_id) = picked_id {
                    actions.push(UiAction::ActivateAiModel {
                        backend: LocalAiBackend::BuiltIn,
                        model_id,
                    });
                }
                if view.local_llm_status.running
                    && widgets::secondary_btn(ui, p, "Unload", true)
                        .on_hover_text("Free GPU VRAM now (0 MB idle)")
                        .clicked()
                {
                    actions.push(UiAction::UnloadLocalAiNow);
                }
            },
        );

        if window.allows_ai_pin() {
            compact_divider(ui, p);
            compact_window_ai_pin_row(
                ui,
                p,
                view,
                window,
                "quick_engine_ai_pin",
                actions,
            );
        }
    });
}

#[derive(Clone, Copy)]
struct CrossWindowSearchEntry {
    title: &'static str,
    location: &'static str,
    keywords: &'static str,
    dictation_only_ok: bool,
    dest: CrossWindowDest,
}

#[derive(Clone, Copy)]
enum CrossWindowDest {
    Feature {
        window: FeatureWindow,
        home_tab: Option<HomeOptionsTab>,
        highlight: &'static str,
    },
    SlimTab(SlimPrefsTab),
}

const CROSS_WINDOW_SEARCH_INDEX: &[CrossWindowSearchEntry] = &[
    CrossWindowSearchEntry {
        title: "Call Auto-Detect (Zoom, Teams, Meet, Discord)",
        location: "Meetings > Options",
        keywords: "meeting meetings call auto detect zoom teams meet discord slack wasapi",
        dictation_only_ok: false,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::Meetings,
            home_tab: None,
            highlight: "meetings.call_detect",
        },
    },
    CrossWindowSearchEntry {
        title: "Auto-learn dictionary edits",
        location: "Dictionary > Options",
        keywords: "auto learn auto-learn dictionary edits spelling corrections suggestions",
        dictation_only_ok: true,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::Dictionary,
            home_tab: None,
            highlight: "dictionary.auto_learn",
        },
    },
    CrossWindowSearchEntry {
        title: "Allow paid cloud APIs & Prompt Lab models",
        location: "Prompt Lab > Options",
        keywords: "prompt lab paid cloud api key claude openai gemini model target",
        dictation_only_ok: false,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::PromptLab,
            home_tab: None,
            highlight: "lab.cloud",
        },
    },
    CrossWindowSearchEntry {
        title: "Vibe Coding (@file workspace folders)",
        location: "Prompt Lab > Options",
        keywords: "vibe coding @file workspace folder symbols code repo",
        dictation_only_ok: false,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::PromptLab,
            home_tab: None,
            highlight: "lab.vibe",
        },
    },
    CrossWindowSearchEntry {
        title: "Command Mode hotkey & Rewrite AI pin",
        location: "Rewrite > Options",
        keywords: "command mode rewrite transform recipe hotkey pin model",
        dictation_only_ok: false,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::Rewrite,
            home_tab: None,
            highlight: "rewrite.command",
        },
    },
    CrossWindowSearchEntry {
        title: "Dictation tone, AI rewording & Writing preferences",
        location: "Home > Options > Tone & Style",
        keywords: "tone writing style preferences casual formal tighten keep words fine-tune contractions filler words",
        dictation_only_ok: true,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::Home,
            home_tab: Some(HomeOptionsTab::ToneStyle),
            highlight: "home.tone",
        },
    },
    CrossWindowSearchEntry {
        title: "Quiet / whisper mode, sound cues & media pause",
        location: "Home > Options > Capture",
        keywords: "quiet whisper mode sound cues pack media pause resume stacked messages live preview clipboard",
        dictation_only_ok: true,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::Home,
            home_tab: Some(HomeOptionsTab::Capture),
            highlight: "home.capture",
        },
    },
    CrossWindowSearchEntry {
        title: "Lantern floating card, Classic dodge & voice animation",
        location: "Home > Options > Lantern & Screen",
        keywords: "lantern floating card dodge animation style shader prism waveform screen assistant ask screen",
        dictation_only_ok: true,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::Home,
            home_tab: Some(HomeOptionsTab::LanternScreen),
            highlight: "home.lantern",
        },
    },
    CrossWindowSearchEntry {
        title: "Clear dictation history & App tone exceptions",
        location: "Insights > Options",
        keywords: "clear history delete erase privacy app exceptions auto-match tone export png",
        dictation_only_ok: false,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::Insights,
            home_tab: None,
            highlight: "insights.history",
        },
    },
    CrossWindowSearchEntry {
        title: "My Tools (Toolbox) commands",
        location: "Scratchpad > Options",
        keywords: "toolbox my tools slash commands plugins scratchpad notes",
        dictation_only_ok: false,
        dest: CrossWindowDest::Feature {
            window: FeatureWindow::Scratchpad,
            home_tab: None,
            highlight: "scratchpad.toolbox",
        },
    },
    CrossWindowSearchEntry {
        title: "Color scheme, Layout, Zoom & App mode",
        location: "App Preferences > Look & Mode",
        keywords: "theme color scheme palette layout sidebar desk compact zoom text size app mode dictation only start minimized tray screen share",
        dictation_only_ok: true,
        dest: CrossWindowDest::SlimTab(SlimPrefsTab::LookMode),
    },
    CrossWindowSearchEntry {
        title: "All 4 Global Hotkeys, Microphone & Shared AI Engines",
        location: "App Preferences > Shortcuts & Engines",
        keywords: "hotkey shortcut conflict dictate clean command screen assistant microphone mic speech parakeet whisper local ai ollama gpu vram benchmark download",
        dictation_only_ok: true,
        dest: CrossWindowDest::SlimTab(SlimPrefsTab::ShortcutsEngines),
    },
    CrossWindowSearchEntry {
        title: "Updates, MCP server, CLI, Deep Links & Diagnostics",
        location: "App Preferences > System & Connections",
        keywords: "updates version github mcp server cli draftr-cli deep links diagnostics logs bug feedback crash",
        dictation_only_ok: true,
        dest: CrossWindowDest::SlimTab(SlimPrefsTab::SystemConnections),
    },
];

/// Slim 3-tab App Preferences hub + cross-window `"Find any setting..."` jumper.
/// Derives active tab directly from `settings_ui.section` and shares `SETTINGS_SEARCH_ID` /
/// `settings_ui.filter` so CLI flags, deeplinks, tours, and `Esc` focus-return stay unified.
pub fn render_slim_app_preferences(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    settings_ui: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let active_tab = SlimPrefsTab::from_section(settings_ui.section);
    if active_tab != SlimPrefsTab::ShortcutsEngines || view.settings.dictation_only {
        settings_ui.screen_assistant_open = false;
        settings::clear_drilldown_temp_state(ui.ctx(), false, true);
    }
    if active_tab != SlimPrefsTab::ShortcutsEngines {
        settings_ui.voice_modal = 0;
        settings::clear_drilldown_temp_state(ui.ctx(), true, false);
        settings_ui.style_ui.exception_app_input.clear();
        settings_ui.style_ui.exception_error = None;
    }

    let avail_w = ui.available_width().max(220.0);
    let compact = avail_w < 540.0 || view.settings.layout == LayoutId::Compact;

    // Header + Cross-window search box (always uses SETTINGS_SEARCH_ID + settings_ui.filter)
    let mut enter_submitted = false;
    if compact {
        let hdr = ui.vertical(|ui| {
            widgets::page_title(ui, p, "App Preferences");
            ui.add_space(6.0);
            enter_submitted = widgets::search_box(
                ui,
                p,
                &mut settings_ui.filter,
                "Find any setting across Draftr...",
                Some(crate::ui::SETTINGS_SEARCH_ID),
                "Clear search",
                Some(avail_w),
            );
        });
        view.tour_registry.track("settings.header", &hdr.response);
    } else {
        let search_w = 290.0_f32;
        let left_w = (avail_w - search_w - 8.0).max(140.0);
        let hdr = ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                vec2(left_w, 34.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_width(left_w);
                    widgets::page_title(ui, p, "App Preferences");
                },
            );
            ui.allocate_ui_with_layout(
                vec2(search_w, 34.0),
                Layout::top_down(Align::Min),
                |ui| {
                    enter_submitted = widgets::search_box(
                        ui,
                        p,
                        &mut settings_ui.filter,
                        "Find any setting across Draftr...",
                        Some(crate::ui::SETTINGS_SEARCH_ID),
                        "Clear search",
                        Some(search_w),
                    );
                },
            );
        });
        view.tour_registry.track("settings.header", &hdr.response);
    }

    // Cross-window search jump results
    let q = settings_ui.filter.trim().to_lowercase();
    if !q.is_empty() {
        let tokens = crate::ui::query_tokens(&q);
        let hits: Vec<CrossWindowSearchEntry> = CROSS_WINDOW_SEARCH_INDEX
            .iter()
            .copied()
            .filter(|e| !view.settings.dictation_only || e.dictation_only_ok)
            .filter(|e| {
                let hay = format!("{} {} {}", e.title, e.location, e.keywords).to_lowercase();
                tokens.iter().all(|tok| hay.contains(tok))
            })
            .collect();

        ui.add_space(8.0);
        widgets::frame_titled(ui, p, "Matching settings across Draftr", None, false, |ui| {
            if hits.is_empty() {
                ui.label(
                    RichText::new("No matching settings found. Try \"meeting\", \"tone\", \"auto-learn\", \"cloud\", or \"hotkey\".")
                        .size(12.5)
                        .color(p.muted),
                );
            } else {
                let mut activate: Option<CrossWindowDest> =
                    enter_submitted.then(|| hits[0].dest);
                for entry in &hits {
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(ui.available_width().max(180.0), 38.0),
                        Sense::click(),
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            format!("{} ({})", entry.title, entry.location),
                        )
                    });
                    if resp.hovered() || resp.has_focus() {
                        ui.painter()
                            .rect_filled(r, CornerRadius::same(7), p.surface2);
                    }
                    ui.painter().text(
                        pos2(r.left() + 8.0, r.top() + 12.0),
                        Align2::LEFT_CENTER,
                        entry.title,
                        FontId::new(13.0, FontFamily::Name("semibold".into())),
                        p.fg,
                    );
                    ui.painter().text(
                        pos2(r.left() + 8.0, r.top() + 27.0),
                        Align2::LEFT_CENTER,
                        entry.location,
                        FontId::proportional(11.3),
                        Palette::ensure_text_aa(p.accent, p.surface, p.fg),
                    );
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        activate = Some(entry.dest);
                    }
                }
                if let Some(dest) = activate {
                    settings_ui.filter.clear();
                    match dest {
                        CrossWindowDest::SlimTab(tab) => {
                            settings_ui.section = tab.default_section();
                        }
                        CrossWindowDest::Feature {
                            window,
                            home_tab,
                            highlight,
                        } => {
                            actions.push(UiAction::JumpToFeatureSetting {
                                window,
                                home_tab,
                                highlight,
                            });
                        }
                    }
                }
            }
        });
        ui.add_space(10.0);
    }

    ui.add_space(8.0);

    // 3 calm App Preferences tabs
    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            let inner_w = (avail_w - 10.0).max(200.0);
            ui.set_width(inner_w);
            let gap = 4.0_f32;
            let col_w = ((inner_w - gap * 2.0) / 3.0).floor().max(72.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for tab in SlimPrefsTab::ALL {
                    let active = active_tab == tab;
                    let (r, resp) = ui.allocate_exact_size(vec2(col_w, 32.0), Sense::click());
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            active,
                            tab.label(),
                        )
                    });
                    let fill = if active {
                        blend(p.surface, p.accent, if p.dark { 0.22 } else { 0.14 })
                    } else if resp.hovered() {
                        p.surface2
                    } else {
                        Color32::TRANSPARENT
                    };
                    if fill != Color32::TRANSPARENT {
                        ui.painter().rect_filled(r, CornerRadius::same(7), fill);
                    }
                    if active || resp.has_focus() {
                        ui.painter().rect_stroke(
                            r,
                            CornerRadius::same(7),
                            Stroke::new(if resp.has_focus() { 1.6_f32 } else { 1.1_f32 }, p.accent),
                            StrokeKind::Inside,
                        );
                    }
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        tab.label(),
                        FontId::new(
                            if compact { 11.2 } else { 12.6 },
                            FontFamily::Name("semibold".into()),
                        ),
                        if active || resp.hovered() { p.fg } else { p.muted },
                    );
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        settings_ui.section = tab.default_section();
                        if tab != SlimPrefsTab::ShortcutsEngines {
                            settings_ui.screen_assistant_open = false;
                            settings_ui.voice_modal = 0;
                        }
                    }
                }
            });
        });

    ui.add_space(12.0);

    match active_tab {
        SlimPrefsTab::LookMode => {
            widgets::frame_titled(ui, p, "App mode & startup", None, false, |ui| {
                settings::setting_row(
                    ui,
                    p,
                    "App mode",
                    Some("Dictation Only focuses on voice-to-text, Dictionary, and App Preferences. Full Workspace unlocks Writing, Meetings, Scratchpad, Tasks, and Insights."),
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            for (dict_only, lbl) in [
                                (true, "Dictation Only"),
                                (false, "Full Workspace"),
                            ] {
                                let active = view.settings.dictation_only == dict_only;
                                if settings::pill_toggle_btn(ui, p, lbl, active).clicked()
                                    && !active
                                {
                                    actions.push(UiAction::SetDictationOnly(dict_only));
                                }
                            }
                        });
                    },
                );
                ui.add_space(8.0);
                widgets::hline_soft(ui, p);
                ui.add_space(8.0);
                let mut start_min = view.settings.start_minimized_to_tray;
                if settings::setting_toggle_row(
                    ui,
                    p,
                    "Start minimized to tray",
                    Some("Launch quietly in the system tray until you press your dictation hotkey or click the tray icon."),
                    &mut start_min,
                ) {
                    actions.push(UiAction::SetStartMinimizedToTray(start_min));
                }
            });
            ui.add_space(12.0);
            settings::render_appearance(ui, p, view, settings_ui, actions);
        }
        SlimPrefsTab::ShortcutsEngines => {
            if settings::render_screen_assistant_drilldown(
                ui,
                p,
                view,
                settings_ui,
                "Shortcuts & Engines",
                true,
                actions,
            ) {
                return;
            }
            render_unified_hotkeys_card(ui, p, view, actions);
            if !view.settings.dictation_only {
                ui.add_space(12.0);
                settings::render_screen_assistant_summary_card(ui, p, view, settings_ui);
            }
            ui.add_space(12.0);
            settings::render_voice_ai(ui, p, view, settings_ui, actions);
            ui.add_space(12.0);
            settings::render_system_shortcuts_card(ui, p, view);
        }
        SlimPrefsTab::SystemConnections => {
            settings::render_system_updates_card(ui, p, view, actions);
            settings::render_codex_live_setup(ui, p, view, actions);
            if !view.settings.dictation_only {
                ui.add_space(12.0);
                settings::render_prompt_lab_cloud_card(ui, p, view, settings_ui, actions);
                ui.add_space(12.0);
                let mcp_sc = ui.scope(|ui| {
                    settings::render_integrations_mcp_card(ui, p, view, settings_ui, actions);
                });
                settings::maybe_highlight_search_target(
                    ui,
                    p,
                    settings_ui,
                    "integrations.mcp",
                    mcp_sc.response.rect,
                );
                ui.add_space(12.0);
                let cli_sc = ui.scope(|ui| {
                    settings::render_integrations_cli_card(ui, p, settings_ui, actions);
                });
                settings::maybe_highlight_search_target(
                    ui,
                    p,
                    settings_ui,
                    "integrations.tools",
                    cli_sc.response.rect,
                );
                ui.add_space(12.0);
                let dl_sc = ui.scope(|ui| {
                    settings::render_integrations_deeplink_card(ui, p, view, settings_ui, actions);
                });
                settings::maybe_highlight_search_target(
                    ui,
                    p,
                    settings_ui,
                    "integrations.deeplinks",
                    dl_sc.response.rect,
                );
            }
            ui.add_space(12.0);
            settings::render_system_maintenance_card(ui, p, view, settings_ui, actions);
            ui.add_space(12.0);
            settings::render_system_diagnostics_card(
                ui,
                p,
                view.settings.dictation_only,
                settings_ui,
                actions,
            );
        }
    }

    // Feature-owned directory strip so nobody ever wonders where a feature setting went
    ui.add_space(14.0);
    widgets::frame_titled(
        ui,
        p,
        "Feature-specific options live inside each window",
        None,
        false,
        |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new("Jump directly to any window with its Options sheet open:")
                        .size(12.2)
                        .color(p.muted),
                )
                .wrap(),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let destinations: &[(FeatureWindow, &str, bool)] = &[
                    (FeatureWindow::Home, "Home · Capture, Tone & Lantern", true),
                    (
                        FeatureWindow::Rewrite,
                        "Rewrite · Command Mode & AI pin",
                        false,
                    ),
                    (
                        FeatureWindow::PromptLab,
                        "Prompt Lab · Cloud & @file",
                        false,
                    ),
                    (FeatureWindow::Meetings, "Meetings · Call Auto-Detect", false),
                    (FeatureWindow::Dictionary, "Dictionary · Auto-learn", true),
                    (
                        FeatureWindow::Insights,
                        "Insights · App tones & Clear history",
                        false,
                    ),
                ];
                for &(win, lbl, ok_dict_only) in destinations {
                    if view.settings.dictation_only && !ok_dict_only {
                        continue;
                    }
                    if widgets::secondary_btn(ui, p, lbl, true).clicked() {
                        actions.push(UiAction::JumpToFeatureSetting {
                            window: win,
                            home_tab: None,
                            highlight: "directory",
                        });
                    }
                }
            });
        },
    );
    ui.add_space(16.0);
}

/// Unified 4-hotkey conflict map (Dictate, Clean Dictate, Command Mode, Screen Assistant)
/// all editable from one card in App Preferences > Shortcuts & Engines.
fn render_unified_hotkeys_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(
        ui,
        p,
        "Global Hotkeys (Conflict Map)",
        Some("4 slots"),
        false,
        |ui| {
            let keys_scope = ui.scope(|ui| {
                settings::setting_row(
                    ui,
                    p,
                    "Dictate & Paste",
                    Some(if cfg!(windows) && view.settings.smart_taps { "Double tap to start or hold to talk." } else { "Hold to talk or tap to lock hands-free. Local speech only." }),
                    |ui| {
                        let lbl = if view.hotkey_display.is_empty() {
                            if cfg!(target_os = "macos") {
                                "Right Option"
                            } else {
                                "Right Ctrl"
                            }
                        } else {
                            view.hotkey_display
                        };
                        let max_w = ui.available_width().max(120.0);
                        let resp = widgets::shortcut_well(
                            ui,
                            p,
                            lbl,
                            widgets::KeycapStyle::STANDARD,
                            Some(max_w),
                        );
                        if resp.clicked() {
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(Id::new("hotkey_modal_opener_id"), resp.id);
                            });
                            actions.push(UiAction::OpenHotkeyPicker);
                        }
                    },
                );
                ui.add_space(8.0);
                widgets::hline_soft(ui, p);
                ui.add_space(8.0);

                settings::smart_taps_row(ui, p, view, actions);
                settings::setting_row(
                    ui,
                    p,
                    "Dictate, Clean & Paste hotkey",
                    Some("Hold or tap hands-free with automatic local AI cleanup."),
                    |ui| {
                        let clean_raw = view
                            .settings
                            .clean_hotkey
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        let lbl = clean_raw
                            .map_or_else(|| "Not set".to_owned(), winput::hotkey_label);
                        let max_w = ui.available_width().max(120.0);
                        let resp = widgets::shortcut_well(
                            ui,
                            p,
                            &lbl,
                            widgets::KeycapStyle::STANDARD,
                            Some(max_w),
                        );
                        if resp.clicked() {
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(Id::new("hotkey_modal_opener_id"), resp.id);
                            });
                            actions.push(UiAction::OpenCleanHotkeyPicker);
                        }
                    },
                );
            });
            view.tour_registry
                .track("settings.dictation_keys", &keys_scope.response);

                if !view.settings.dictation_only {
                    ui.add_space(8.0);
                    widgets::hline_soft(ui, p);
                    ui.add_space(8.0);

                    settings::setting_row(
                        ui,
                        p,
                        "Command Mode",
                        Some("Highlight text in any app and speak an edit."),
                        |ui| {
                            if let Some(next_hk) = settings::render_secondary_hotkey_combo(
                                ui,
                                "unified_command_hotkey",
                                view.settings.command_hotkey,
                                |hk| {
                                    settings::secondary_hotkey_conflict_label(
                                        hk,
                                        view.settings,
                                        crate::settings_bridge::HotkeySlot::CommandMode,
                                    )
                                },
                            ) {
                                actions.push(UiAction::SetCommandHotkey(next_hk));
                            }
                        },
                    );
                    let ctrl_c_bound = view
                        .settings
                        .registered_hotkey
                        .as_deref()
                        .is_some_and(|h| h.eq_ignore_ascii_case("ctrl+c"))
                        || view
                            .settings
                            .clean_hotkey
                            .as_deref()
                            .is_some_and(|h| h.eq_ignore_ascii_case("ctrl+c"));
                    if ctrl_c_bound && view.settings.command_hotkey.is_some() {
                        ui.add_space(6.0);
                        let fill = blend(p.surface, p.amber, 0.14);
                        let txt = Palette::ensure_text_aa(p.amber, fill, p.fg);
                        Frame::default()
                            .fill(fill)
                            .stroke(Stroke::new(1.0_f32, p.amber.gamma_multiply(0.6)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(
                                        "Command Mode is paused while Ctrl+C is assigned to a dictation hotkey.",
                                    )
                                    .size(12.0)
                                    .color(txt),
                                );
                            });
                    }

                    ui.add_space(8.0);
                    widgets::hline_soft(ui, p);
                    ui.add_space(8.0);

                    settings::setting_row(
                        ui,
                        p,
                        "Screen Assistant",
                        Some("Captures once on press, answers out loud, leaves clipboard alone."),
                        |ui| {
                            if let Some(next_hk) = settings::render_secondary_hotkey_combo(
                                ui,
                                "unified_assistant_hotkey",
                                view.settings.assistant_hotkey,
                                |hk| {
                                    settings::secondary_hotkey_conflict_label(
                                        hk,
                                        view.settings,
                                        crate::settings_bridge::HotkeySlot::ScreenAssistant,
                                    )
                                },
                            ) {
                                actions.push(UiAction::SetAssistantHotkey(next_hk));
                            }
                        },
                    );
                }

                ui.add_space(8.0);
                widgets::hline_soft(ui, p);
                ui.add_space(8.0);

                let mic_help = if view.settings.dictation_only {
                    "Input device used for dictation."
                } else {
                    "Input device used for dictation and meeting notes."
                };
                settings::setting_row(ui, p, "Microphone", Some(mic_help), |ui| {
                    let mut selected = view.settings.microphone.clone();
                    let current_label = if selected.is_empty() {
                        DEFAULT_MIC_LABEL.to_owned()
                    } else {
                        selected.clone()
                    };
                    let mut changed = false;
                    let avail_w = ui.available_width();
                    let refresh_w = 72.0_f32;
                    let gap = 6.0_f32;
                    let combo_w = (avail_w - refresh_w - gap).clamp(120.0, 220.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        widgets::bounded_combo(
                            ui,
                            "slim_prefs_microphone",
                            &current_label,
                            Some(&current_label),
                            combo_w,
                            |ui| {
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
                                    if ui.selectable_value(&mut selected, mic.clone(), mic).changed()
                                    {
                                        changed = true;
                                    }
                                }
                            },
                        );
                        if widgets::secondary_btn(ui, p, "Refresh", true)
                            .on_hover_text("Re-scan connected Windows audio input devices")
                            .clicked()
                        {
                            actions.push(UiAction::RefreshMics);
                        }
                    });
                    if changed {
                        actions.push(UiAction::SetMicrophone(selected));
                    }
                });
                if view.mics.is_empty() {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "No microphone detected. Plug in a mic or check Windows sound settings, then choose Refresh.",
                            )
                            .size(12.0)
                            .color(Palette::ensure_text_aa(p.amber, p.surface, p.fg)),
                        )
                        .wrap(),
                    );
                }
            },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Settings;
    use crate::theme::{LayoutId, ThemeId};
    use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif"] {
            fonts
                .families
                .insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        ctx
    }

    fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        let mut out = Vec::new();
        for cs in shapes {
            collect_shape_texts(&cs.shape, &mut out);
        }
        out
    }

    fn collect_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::epaint::Shape::Vec(v) => {
                for s in v {
                    collect_shape_texts(s, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn slim_prefs_tab_derives_from_settings_section() {
        assert_eq!(
            SlimPrefsTab::from_section(SettingsSection::Appearance),
            SlimPrefsTab::LookMode
        );
        assert_eq!(
            SlimPrefsTab::from_section(SettingsSection::General),
            SlimPrefsTab::ShortcutsEngines
        );
        assert_eq!(
            SlimPrefsTab::from_section(SettingsSection::VoiceAi),
            SlimPrefsTab::ShortcutsEngines
        );
        assert_eq!(
            SlimPrefsTab::from_section(SettingsSection::Integrations),
            SlimPrefsTab::SystemConnections
        );
        assert_eq!(
            SlimPrefsTab::from_section(SettingsSection::PromptLab),
            SlimPrefsTab::SystemConnections
        );
        assert_eq!(
            SlimPrefsTab::from_section(SettingsSection::System),
            SlimPrefsTab::SystemConnections
        );
        for tab in SlimPrefsTab::ALL {
            assert_eq!(SlimPrefsTab::from_section(tab.default_section()), tab);
        }
    }

    #[test]
    fn dictionary_auto_learn_toggles_in_place() {
        let settings = Settings {
            auto_learn_edits: true,
            ..Default::default()
        };
        let p = ThemeId::MidnightBeacon.palette();

        let ctx = test_ctx();
        let mut state = crate::ui::DictionaryUiState::default();
        let mut actions = Vec::new();
        let mut badge_pos = Pos2::ZERO;
        let out = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let view = crate::ui::make_test_view(Page::Dictionary, &settings);
                crate::ui::personalize::render_dictionary_and_snippets(
                    ui,
                    &p,
                    &view,
                    &mut state,
                    &mut actions,
                );
            });
        });
        for cs in &out.shapes {
            if let egui::epaint::Shape::Text(t) = &cs.shape {
                if t.galley.text() == "Auto-learn: ON" {
                    badge_pos = t.pos + t.galley.size() * 0.5;
                }
            }
        }
        assert_ne!(badge_pos, Pos2::ZERO, "Auto-learn badge must render");

        let mut raw = RawInput::default();
        raw.events.push(Event::PointerMoved(badge_pos));
        raw.events.push(Event::PointerButton {
            pos: badge_pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        raw.events.push(Event::PointerButton {
            pos: badge_pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        actions.clear();
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let view = crate::ui::make_test_view(Page::Dictionary, &settings);
                crate::ui::personalize::render_dictionary_and_snippets(
                    ui,
                    &p,
                    &view,
                    &mut state,
                    &mut actions,
                );
            });
        });
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, UiAction::SetAutoLearnEdits(false))),
            "Dictionary Auto-learn badge must toggle in place, got {actions:?}"
        );
    }

    #[test]
    fn compact_feature_options_scrim_paints_strictly_beneath_sheet_and_esc_closes() {
        let settings = Settings {
            layout: LayoutId::Compact,
            ..Default::default()
        };
        let p = ThemeId::MidnightBeacon.palette();
        let ctx = test_ctx();
        let mut fo = FeatureOptionsUiState {
            open_window: Some(FeatureWindow::Meetings),
            ..Default::default()
        };
        let mut su = SettingsUiState::default();
        let mut sys_audio = true;
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
                ..Default::default()
            };
            out = ctx.run(raw, |ctx| {
                let mut view = crate::ui::make_test_view(Page::Meetings, &settings);
                view.feature_options_open = fo.open_window;
                let mut actions = Vec::new();
                render_active_feature_overlay(
                    ctx,
                    &p,
                    &view,
                    &mut fo,
                    &mut su,
                    &mut sys_audio,
                    false,
                    &mut actions,
                );
            });
        }
        let texts = collect_texts(&out.shapes);
        assert!(
            texts.iter().any(|t| t.contains("Meetings options")),
            "Meetings options sheet must render, got {texts:?}"
        );
        // Verify Order::Middle scrim shape precedes Order::Foreground sheet text
        let first_text_idx = out
            .shapes
            .iter()
            .position(|s| matches!(s.shape, egui::epaint::Shape::Text(_)))
            .expect("sheet text must exist");
        assert!(first_text_idx > 0, "scrim must paint before sheet text");
        for cs in &out.shapes {
            if let egui::epaint::Shape::Text(t) = &cs.shape {
                if t.galley.text().chars().count() >= 4 {
                    assert!(
                        t.galley.size().x >= 18.0 && t.pos.x + t.galley.size().x <= 480.0,
                        "compact sheet text '{}' must not squish or overflow 480px (pos={:?}, size={:?})",
                        t.galley.text(),
                        t.pos,
                        t.galley.size()
                    );
                }
            }
        }

        // Pressing Esc while an inner ComboBox popup is open leaves the Options sheet open
        ctx.memory_mut(|m| m.open_popup(Id::new("dummy_combo_popup")));
        let esc_popup_raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(esc_popup_raw, |ctx| {
            let mut view = crate::ui::make_test_view(Page::Meetings, &settings);
            view.feature_options_open = fo.open_window;
            let mut actions = Vec::new();
            render_active_feature_overlay(
                ctx,
                &p,
                &view,
                &mut fo,
                &mut su,
                &mut sys_audio,
                false,
                &mut actions,
            );
        });
        assert_eq!(
            fo.open_window,
            Some(FeatureWindow::Meetings),
            "Esc while an inner popup is open must not close the Options sheet"
        );
        ctx.memory_mut(|m| m.close_popup());

        // Pressing Esc while a higher modal (Hotkey Picker / Tour) sits above must leave sheet open
        let esc_modal_raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(esc_modal_raw, |ctx| {
            let mut view = crate::ui::make_test_view(Page::Meetings, &settings);
            view.feature_options_open = fo.open_window;
            let mut actions = Vec::new();
            render_active_feature_overlay(
                ctx,
                &p,
                &view,
                &mut fo,
                &mut su,
                &mut sys_audio,
                true,
                &mut actions,
            );
        });
        assert_eq!(
            fo.open_window,
            Some(FeatureWindow::Meetings),
            "Esc while a modal/tour sits above must not close the Options sheet underneath"
        );

        // Pressing Esc once no inner popup or higher modal is open closes the sheet cleanly
        let esc_raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(esc_raw, |ctx| {
            let mut view = crate::ui::make_test_view(Page::Meetings, &settings);
            view.feature_options_open = fo.open_window;
            let mut actions = Vec::new();
            render_active_feature_overlay(
                ctx,
                &p,
                &view,
                &mut fo,
                &mut su,
                &mut sys_audio,
                false,
                &mut actions,
            );
        });
        assert!(
            fo.open_window.is_none(),
            "Esc must close Feature Options sheet"
        );
    }

    #[test]
    fn per_window_ai_pin_stays_scoped_and_preserves_shared_home() {
        let settings = Settings {
            local_ai_backend: LocalAiBackend::Ollama,
            local_model: "qwen2.5:7b".into(),
            local_ai_model_id: "qwen2.5-1.5b".into(),
            meetings_ai_model_override: Some("qwen3-4b".into()),
            ..Default::default()
        };

        let mut installed = std::collections::HashSet::new();
        installed.insert("qwen2.5-1.5b".to_owned());
        installed.insert("qwen3-4b".to_owned());
        let mut status = crate::ui::test_stores().local_llm_status.clone();
        status.runtime_installed = true;
        let ollama_models = vec!["qwen2.5:7b".to_owned()];

        let mut view = crate::ui::make_test_view(Page::Meetings, &settings);
        view.installed_local_llm_ids = &installed;
        view.local_llm_status = &status;
        view.ollama_available = true;
        view.models = &ollama_models;

        let (home_lbl, home_pinned) = window_ai_chip_label(&view, FeatureWindow::Home);
        let (meet_lbl, meet_pinned) = window_ai_chip_label(&view, FeatureWindow::Meetings);
        assert!(
            !home_pinned && home_lbl.contains("Ollama"),
            "Home reflects Ollama backend: {home_lbl}"
        );
        assert!(
            meet_pinned && meet_lbl.contains("Pinned"),
            "Meetings pinned Built-in model: {meet_lbl}"
        );

        // Runtime failure or missing install must never falsely claim healthy Built-in model
        let mut err_status = status.clone();
        err_status.last_error = Some("Vulkan failed".into());
        view.local_llm_status = &err_status;
        let (err_lbl, _) = window_ai_chip_label(&view, FeatureWindow::Meetings);
        assert!(
            err_lbl.contains("error"),
            "Pinned Built-in failure must surface honestly: {err_lbl}"
        );

        // Pinning a Built-in model overrides Ollama backend so uses_builtin_local_ai routes properly
        let eff_meet = settings.with_meetings_ai_override();
        let eff_rewrite = settings.with_rewrite_ai_override();
        assert_eq!(eff_meet.local_ai_model_id, "qwen3-4b");
        assert_eq!(eff_meet.local_ai_backend, LocalAiBackend::BuiltIn);
        assert!(crate::engine::uses_builtin_local_ai(&eff_meet));
        assert_eq!(eff_rewrite.local_ai_model_id, "qwen2.5-1.5b");
        assert_eq!(eff_rewrite.local_ai_backend, LocalAiBackend::Ollama);
    }

    #[test]
    fn rich_lantern_gear_grows_and_emits_controls() {
        let mut st = crate::lantern::State::default();
        st.set_rich_gear(true, false, true);
        let card = crate::lantern::Card {
            generation: 1,
            recording: true,
            recovery: false,
            show_lab_action: false,
            speaking: false,
            caption: "Release to finish",
            text: "",
            status: "Listening",
        };
        st.use_regular_recording_design(&card, false);
        st.toggle_card_settings();
        let ctx = egui::Context::default();
        let out = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = st.draw_recording_card_embedded(ui, &card, 0.5);
            });
        });
        let texts = collect_texts(&out.shapes);
        assert!(
            texts.iter().any(|t| t == "Dodge"),
            "Rich gear must show Dodge: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Quiet"),
            "Rich gear must show Quiet: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Sounds"),
            "Rich gear must show Sounds: {texts:?}"
        );
    }

    #[test]
    fn slim_prefs_search_finds_meeting_call_detect_and_emits_jump() {
        let settings = Settings::default();
        let p = ThemeId::MidnightBeacon.palette();
        let ctx = test_ctx();
        let mut su = SettingsUiState {
            filter: "meeting".into(),
            ..Default::default()
        };
        let mut actions = Vec::new();
        let out = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let view = crate::ui::make_test_view(Page::Settings, &settings);
                render_slim_app_preferences(ui, &p, &view, &mut su, &mut actions);
            });
        });
        let texts = collect_texts(&out.shapes);
        assert!(
            texts.iter().any(|t| t.contains("Call Auto-Detect")),
            "Searching 'meeting' must find Call Auto-Detect: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("Meetings > Options")),
            "Must show owning window destination: {texts:?}"
        );
    }

    #[test]
    fn all_feature_windows_render_options_without_panic() {
        let settings = Settings::default();
        let p = ThemeId::MidnightBeacon.palette();
        for win in [
            FeatureWindow::Home,
            FeatureWindow::Rewrite,
            FeatureWindow::PromptLab,
            FeatureWindow::Meetings,
            FeatureWindow::Scratchpad,
            FeatureWindow::Tasks,
            FeatureWindow::Dictionary,
            FeatureWindow::Insights,
        ] {
            let ctx = test_ctx();
            let mut fo = FeatureOptionsUiState {
                open_window: Some(win),
                ..Default::default()
            };
            let mut su = SettingsUiState::default();
            let mut sys_audio = true;
            let mut actions = Vec::new();
            let _ = ctx.run(RawInput::default(), |ctx| {
                let mut view = crate::ui::make_test_view(win.to_page(), &settings);
                view.feature_options_open = Some(win);
                render_active_feature_overlay(
                    ctx,
                    &p,
                    &view,
                    &mut fo,
                    &mut su,
                    &mut sys_audio,
                    false,
                    &mut actions,
                );
            });
        }
    }

    #[test]
    fn speech_switcher_help_is_shared_across_backends() {
        let ctx = test_ctx();
        let settings = Settings::default();
        let p = ThemeId::ClassicBlueprint.palette();
        let window = FeatureWindow::Home;
        let draw = |time, events| {
            ctx.run(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
                time: Some(time),
                events,
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let view = crate::ui::make_test_view(window.to_page(), &settings);
                    render_engine_quick_switcher_body(ui, &p, &view, window, &mut Vec::new());
                });
            })
        };
        let out = draw(0.0, vec![]);
        let tip = out.shapes.iter().find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == "Speech engine" =>
                Some(t.pos + vec2(t.galley.size().x + 16.0, t.galley.size().y / 2.0)),
            _ => None,
        }).unwrap();
        draw(1.0, vec![Event::PointerMoved(tip)]);
        let text = collect_texts(&draw(1.7, vec![]).shapes).join(" ");
        assert!(text.contains("Runs locally for dictation and Meetings."), "{text}");
    }

    #[test]
    fn all_feature_options_popovers_fit_without_scroll_at_wide_and_compact() {
        fn panel_outer_bounds(shapes: &[egui::epaint::ClippedShape], screen_h: f32) -> (f32, f32) {
            let mut max_bottom = 0.0_f32;
            let mut max_h = 0.0_f32;
            for cs in shapes {
                if let egui::epaint::Shape::Rect(r) = &cs.shape {
                    if r.rect.height() < screen_h - 10.0 && r.rect.width() > 200.0 {
                        max_bottom = max_bottom.max(r.rect.bottom());
                        max_h = max_h.max(r.rect.height());
                    }
                }
            }
            (max_bottom, max_h)
        }

        let p = ThemeId::MidnightBeacon.palette();
        let viewports = [
            (LayoutId::Sidebar, false, vec2(1080.0, 780.0)),
            (LayoutId::Compact, false, vec2(480.0, 760.0)),
            (LayoutId::Compact, true, vec2(480.0, 560.0)),
        ];

        for (layout, dict_only, size) in viewports {
            let settings = Settings {
                layout,
                dictation_only: dict_only,
                toolbox_file_path: "C:\\repo\\toolbox.md".into(),
                vibe_coding_roots: vec!["C:\\repo".into()],
                ..Default::default()
            };
            let mut running_status = crate::ui::test_stores().local_llm_status.clone();
            running_status.runtime_installed = true;
            running_status.running = true;
            running_status.model_id = Some("qwen2.5-1.5b".into());
            let mics = vec!["SteelSeries Sonar - Microphone".to_owned()];

            let mut cases: Vec<(&str, FeatureWindow, HomeOptionsTab, LabOptionsTab, bool)> = vec![
                (
                    "Home/Capture",
                    FeatureWindow::Home,
                    HomeOptionsTab::Capture,
                    LabOptionsTab::AiCloud,
                    false,
                ),
                (
                    "Home/Style",
                    FeatureWindow::Home,
                    HomeOptionsTab::ToneStyle,
                    LabOptionsTab::AiCloud,
                    false,
                ),
                (
                    "Home/Lantern",
                    FeatureWindow::Home,
                    HomeOptionsTab::LanternScreen,
                    LabOptionsTab::AiCloud,
                    false,
                ),
                (
                    "Dictionary",
                    FeatureWindow::Dictionary,
                    HomeOptionsTab::Capture,
                    LabOptionsTab::AiCloud,
                    false,
                ),
                (
                    "Home/MicAI",
                    FeatureWindow::Home,
                    HomeOptionsTab::Capture,
                    LabOptionsTab::AiCloud,
                    true,
                ),
            ];
            if !dict_only {
                cases.extend([
                    (
                        "Rewrite",
                        FeatureWindow::Rewrite,
                        HomeOptionsTab::Capture,
                        LabOptionsTab::AiCloud,
                        false,
                    ),
                    (
                        "PromptLab/AiCloud",
                        FeatureWindow::PromptLab,
                        HomeOptionsTab::Capture,
                        LabOptionsTab::AiCloud,
                        false,
                    ),
                    (
                        "PromptLab/Coding",
                        FeatureWindow::PromptLab,
                        HomeOptionsTab::Capture,
                        LabOptionsTab::Coding,
                        false,
                    ),
                    (
                        "Meetings",
                        FeatureWindow::Meetings,
                        HomeOptionsTab::Capture,
                        LabOptionsTab::AiCloud,
                        false,
                    ),
                    (
                        "Scratchpad",
                        FeatureWindow::Scratchpad,
                        HomeOptionsTab::Capture,
                        LabOptionsTab::AiCloud,
                        false,
                    ),
                    (
                        "Tasks",
                        FeatureWindow::Tasks,
                        HomeOptionsTab::Capture,
                        LabOptionsTab::AiCloud,
                        false,
                    ),
                    (
                        "Insights",
                        FeatureWindow::Insights,
                        HomeOptionsTab::Capture,
                        LabOptionsTab::AiCloud,
                        false,
                    ),
                    (
                        "Meetings/MicAI",
                        FeatureWindow::Meetings,
                        HomeOptionsTab::Capture,
                        LabOptionsTab::AiCloud,
                        true,
                    ),
                ]);
            }

            for (label, win, home_tab, lab_tab, is_eng) in cases {
                let ctx = test_ctx();
                let mut fo = FeatureOptionsUiState {
                    open_window: (!is_eng).then_some(win),
                    engine_popover_open_for: is_eng.then_some(win),
                    home_tab,
                    lab_tab,
                    ..Default::default()
                };
                let mut su = SettingsUiState::default();
                let mut sys_audio = true;
                let mut out = egui::FullOutput::default();
                for _ in 0..2 {
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    };
                    out = ctx.run(raw, |ctx| {
                        let mut view = crate::ui::make_test_view(win.to_page(), &settings);
                        view.feature_options_open = fo.open_window;
                        view.engine_popover_open = fo.engine_popover_open_for;
                        view.local_llm_status = &running_status;
                        view.mics = &mics;
                        let mut actions = Vec::new();
                        render_active_feature_overlay(
                            ctx,
                            &p,
                            &view,
                            &mut fo,
                            &mut su,
                            &mut sys_audio,
                            false,
                            &mut actions,
                        );
                    });
                }

                let (bottom, height) = panel_outer_bounds(&out.shapes, size.y);
                assert!(
                    height > 60.0 && height <= 395.0,
                    "{label} at {size:?} (dict_only={dict_only}) must be compact zero-scroll (<=395px), got height={height:.1}px bottom={bottom:.1}px"
                );
                assert!(
                    bottom <= size.y - 64.0,
                    "{label} at {size:?} (dict_only={dict_only}) must clear bottom dock (bottom={bottom:.1}px > limit {:.1}px)",
                    size.y - 64.0
                );
                for cs in &out.shapes {
                    if let egui::epaint::Shape::Text(t) = &cs.shape {
                        if t.galley.text().chars().count() >= 4 {
                            assert!(
                                t.galley.size().x >= 14.0 && t.pos.x + t.galley.size().x <= size.x + 0.5,
                                "{label} at {size:?} text '{}' squished or overflowed (pos={:?}, size={:?})",
                                t.galley.text(),
                                t.pos,
                                t.galley.size()
                            );
                        }
                    }
                }
            }
        }
    }
}
