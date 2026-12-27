//! Compact recording card shared by the floating window and its sample capture.

use crate::lantern_anim::{VoiceAnimState, VoicePalette};
use crate::lantern_style::LanternStyle;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontFamily, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2,
};
use std::time::Duration;

mod action_pill;
mod companion_bar;
mod recording_card;
mod recovery_preview;
mod snippet_launcher;
pub use action_pill::{
    draw_action_pill_in_ui, draw_action_pill_viewport, ActionPillAction, ActionPillState,
    ACTION_PILL_HEIGHT, ACTION_PILL_WIDTH,
};
pub use companion_bar::{companion_bar_size, feeling, is_copied, BarLook};
pub use snippet_launcher::{
    draw_snippet_launcher_viewport, SnippetLauncherAction, SnippetLauncherState,
    SNIPPET_LAUNCHER_HEIGHT, SNIPPET_LAUNCHER_WIDTH,
};
pub use recovery_preview::{CompactRecoveryAction, CompactRecoveryCard};
pub use recording_card::{RECORDING_CARD_HEIGHT, RECORDING_CARD_WIDTH};

pub const WIDTH: f32 = 380.0;
pub const MAX_RECOVERY_STACK: usize = 3;
pub const SAMPLE_TEXT: &str = "Let's ship the release notes right after lunch, and remind Alex to verify the Windows installer before we tag v1.12.";
const HEADER: f32 = 96.0;
const FOOTER: f32 = 48.0;
const STACK_HEADER: f32 = 46.0;
const STACK_EXPANDED: f32 = 122.0;
const STACK_COLLAPSED: f32 = 46.0;
const MARGIN: f32 = 16.0;
const BG: Color32 = Color32::from_rgb(45, 41, 37);
const BORDER: Color32 = Color32::from_rgb(164, 147, 128);
const TEXT: Color32 = Color32::from_rgb(241, 233, 221);
const MUTED: Color32 = Color32::from_rgb(200, 189, 175);
const ACCENT: Color32 = Color32::from_rgb(220, 192, 154);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Action {
    #[default]
    None,
    Cancel,
    Finish,
    Copy,
    SendToLab,
    StopSpeech,
    AssistantSettings,
    SetLanternDodge(bool),
    SetQuietMode(bool),
    SetSounds(bool),
    StepLanternStyle(isize),
    Dismiss,
}

fn clicked_cancel_for_recording(
    ctx: &egui::Context,
    ui: &egui::Ui,
    response: &egui::Response,
    generation: u64,
) -> bool {
    let (pressed, released) = ui.input(|input| {
        let pressed = input.events.iter().any(|event| matches!(event,
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. }
                if response.rect.contains(*pos)));
        (pressed, input.pointer.button_released(egui::PointerButton::Primary))
    });
    let key = response.id.with("recording-at-press");
    let clicked = response.clicked_by(egui::PointerButton::Primary);
    ctx.data_mut(|data| {
        if pressed {
            data.insert_temp(key, generation);
        }
        let clicked_this_recording = clicked && data.get_temp::<u64>(key) == Some(generation);
        if released {
            data.remove::<u64>(key);
        }
        clicked_this_recording
    })
}

/// A single missed-delivery or retained recovery entry displayed in the stacked Lantern card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryItem {
    pub id: u64,
    pub label: String,
    pub text: String,
}

/// Per-item action emitted by [`State::draw_recovery_stack`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum RecoveryAction {
    #[default]
    None,
    Copy(u64),
    SendToLab(u64),
    Dismiss(u64),
    Review,
    ResolveClipboard,
    Hide,
    Reveal(u64),
    More(u64),
}

/// Bounded LIFO stack holding up to [`MAX_RECOVERY_STACK`] (3) missed-delivery recovery items.
#[cfg(test)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryStack {
    items: Vec<RecoveryItem>,
}

#[cfg(test)]
impl RecoveryStack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pushes a recovery item to the top of the stack, deduplicating by `id` and capping at 3 items.
    pub fn push(&mut self, item: RecoveryItem) {
        self.items.retain(|existing| existing.id != item.id);
        self.items.insert(0, item);
        self.items.truncate(MAX_RECOVERY_STACK);
    }

    pub fn remove(&mut self, id: u64) -> Option<RecoveryItem> {
        let pos = self.items.iter().position(|item| item.id == id)?;
        Some(self.items.remove(pos))
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn items(&self) -> &[RecoveryItem] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Stacked recovery card view passed to [`State::draw_recovery_stack`].
pub struct RecoveryCard<'a> {
    pub generation: u64,
    pub items: &'a [RecoveryItem],
    pub show_lab_action: bool,
    pub total: usize,
    pub expanded: Option<u64>,
    pub more: Option<u64>,
    pub pending: bool,
    pub copied: Option<u64>,
}

#[derive(Clone, Copy)]
struct LanternPalette {
    bg: Color32,
    border: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    accent_fg: Color32,
    chip_bg: Color32,
}

impl LanternPalette {
    const fn new(high_contrast: bool) -> Self {
        if high_contrast {
            Self {
                bg: Color32::from_rgb(10, 10, 14),
                border: Color32::from_rgb(235, 235, 245),
                text: Color32::from_rgb(255, 255, 255),
                muted: Color32::from_rgb(215, 222, 235),
                accent: Color32::from_rgb(255, 214, 70),
                accent_fg: Color32::from_rgb(10, 10, 14),
                chip_bg: Color32::from_rgb(28, 28, 36),
            }
        } else {
            Self {
                bg: BG,
                border: BORDER,
                text: TEXT,
                muted: MUTED,
                accent: ACCENT,
                accent_fg: BG,
                chip_bg: Color32::from_rgb(64, 58, 52),
            }
        }
    }

    fn resolve(theme: Option<crate::theme::Palette>, high_contrast: bool) -> Self {
        if high_contrast {
            return Self::new(true);
        }
        let Some(p) = theme else {
            return Self::new(false);
        };
        Self {
            bg: p.surface,
            border: p.line,
            text: p.fg,
            muted: p.muted,
            accent: p.accent,
            accent_fg: p.accent_fg,
            chip_bg: p.surface2,
        }
    }

    fn recovery_label(self, theme: Option<crate::theme::Palette>, high_contrast: bool) -> Color32 {
        if high_contrast {
            return self.accent;
        }
        let amber = theme.map_or(self.accent, |p| p.amber);
        crate::theme::Palette::ensure_text_aa(amber, self.bg, self.text)
    }

    fn voice_palette(self, theme: Option<crate::theme::Palette>, high_contrast: bool) -> VoicePalette {
        if high_contrast {
            VoicePalette {
                tile_bg: self.bg,
                well_bg: Color32::from_rgb(6, 6, 9),
                grid: Color32::from_rgba_unmultiplied(235, 235, 245, 45),
                border: self.border,
                accent: self.accent,
                secondary: self.text,
            }
        } else if let Some(p) = theme {
            VoicePalette {
                tile_bg: p.surface,
                well_bg: p.nav,
                grid: Color32::from_rgba_unmultiplied(p.line.r(), p.line.g(), p.line.b(), 44),
                border: p.line,
                accent: p.accent,
                secondary: p.fg,
            }
        } else {
            VoicePalette::for_lantern()
        }
    }
}

pub struct Card<'a> {
    pub generation: u64,
    pub recording: bool,
    pub recovery: bool,
    pub show_lab_action: bool,
    pub speaking: bool,
    pub caption: &'a str,
    pub text: &'a str,
    pub status: &'a str,
}

#[derive(Default)]
pub struct State {
    generation: Option<u64>,
    window_seq: u64,
    levels: [f32; 5],
    energy: f32,
    last_frame: Option<f64>,
    height: f32,
    avoid: Avoidance,
    recording_card: Option<recording_card::RecordingCard>,
    style: LanternStyle,
    anim: VoiceAnimState,
    animated: bool,
    high_contrast: bool,
    theme_palette: Option<crate::theme::Palette>,
    bar_look: Option<BarLook>,
    companion: Option<companion_bar::Companion>,
    /// There was no app to paste into, so "Copied" is not bad news.
    pub copied_on_purpose: bool,
    hovered: bool,
    exclude_from_capture: bool,
    demo_mode: bool,
    polishing: bool,
    clean_stream: String,
    rich_gear: bool,
    quiet_mode: bool,
    sounds: bool,
    #[cfg(any(windows, target_os = "macos"))]
    applied_capture_exclusion: Option<bool>,
    #[cfg(target_os = "macos")]
    macos_configured_win: usize,
    #[cfg(windows)]
    last_excluded_shadow_hwnd: isize,
    #[cfg(windows)]
    shadow: native_shadow::Shadow,
}

impl State {
    /// Selects the active Lantern voice-indicator animation style.
    pub fn set_style(&mut self, style: LanternStyle) {
        if self.style != style {
            self.style = style;
            self.anim.reset();
        }
    }

    /// Toggles the high-contrast Lantern palette to align with the High Contrast app theme.
    pub fn set_high_contrast(&mut self, high_contrast: bool) {
        self.high_contrast = high_contrast;
    }

    /// Syncs Lantern colors and tactile finish with the active Textured Studio theme (`None` for classic warm stone).
    pub fn set_theme_palette(&mut self, palette: Option<crate::theme::Palette>) {
        self.theme_palette = palette;
    }

    /// Enables surgical Matrix-cipher polishing display on the Lantern while local AI cleanup streams.
    pub fn set_polishing(&mut self, active: bool, clean_stream: &str) {
        self.polishing = active;
        if active {
            if self.clean_stream != clean_stream {
                self.clean_stream.clear();
                self.clean_stream.push_str(clean_stream);
            }
        } else {
            self.clean_stream.clear();
        }
    }

    /// Returns true while the desktop cursor is positioned inside the floating Lantern window.
    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Configures Lantern gear controls (`Classic dodge`, `Quiet mode`, `Sounds`, `Style`).
    pub fn set_rich_gear(&mut self, enabled: bool, quiet_mode: bool, sounds: bool) {
        self.rich_gear = enabled;
        self.quiet_mode = quiet_mode;
        self.sounds = sounds;
    }

    /// Toggles `WDA_EXCLUDEFROMCAPTURE` on the Lantern window (bypassed automatically in demo/screenshot mode).
    #[allow(dead_code)]
    pub fn set_exclude_from_capture(&mut self, exclude: bool) {
        self.exclude_from_capture = exclude;
    }

    /// Marks demo/screenshot mode, which explicitly bypasses `WDA_EXCLUDEFROMCAPTURE` so captures stay visible.
    #[allow(dead_code)]
    pub fn set_demo_mode(&mut self, demo: bool) {
        self.demo_mode = demo;
    }

    /// Effective capture-exclusion flag after applying the demo/screenshot bypass.
    #[allow(dead_code)]
    pub fn effective_exclude_from_capture(&self) -> bool {
        self.exclude_from_capture && !self.demo_mode
    }

    pub fn window_title(&self) -> String {
        format!("Draftr - Lantern ({}-{})", std::process::id(), self.window_seq)
    }

    pub fn repaint_delay(&self, recording: bool) -> Duration {
        // The characters were drawn for 30 redraws a second. Dodging needs the faster rate.
        let dodging = self.recording_card.as_ref().is_some_and(|c| c.motion_enabled);
        if self.bar_look.is_some() && !dodging && !self.avoid.needs_fast_frame() {
            return Duration::from_millis(if self.animated { 33 } else { 50 });
        }
        if recording || self.polishing || self.avoid.needs_fast_frame() {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(50)
        }
    }

    pub fn clear(&mut self) {
        let window_seq = if self.generation.is_some() {
            self.window_seq.wrapping_add(1)
        } else {
            self.window_seq
        };
        let style = self.style;
        let high_contrast = self.high_contrast;
        let theme_palette = self.theme_palette;
        let bar_look = self.bar_look;
        let exclude_from_capture = self.exclude_from_capture;
        let demo_mode = self.demo_mode;
        *self = Self {
            window_seq,
            style,
            high_contrast,
            theme_palette,
            bar_look,
            exclude_from_capture,
            demo_mode,
            ..Self::default()
        };
    }

    pub fn update(&mut self, card: &Card<'_>, t: f64, level: f32, animated: bool) {
        if self.generation != Some(card.generation) {
            let style = self.style;
            let high_contrast = self.high_contrast;
            let theme_palette = self.theme_palette;
            let bar_look = self.bar_look;
            let companion = self.companion.take();
            let hovered = self.hovered;
            let exclude_from_capture = self.exclude_from_capture;
            let demo_mode = self.demo_mode;
            let polishing = self.polishing;
            let clean_stream = std::mem::take(&mut self.clean_stream);
            let rich_gear = self.rich_gear;
            let quiet_mode = self.quiet_mode;
            let sounds = self.sounds;
            #[cfg(any(windows, target_os = "macos"))]
            let applied_capture_exclusion = self.applied_capture_exclusion;
            #[cfg(target_os = "macos")]
            let macos_configured_win = self.macos_configured_win;
            *self = Self {
                generation: Some(card.generation),
                window_seq: self.window_seq,
                style,
                high_contrast,
                theme_palette,
                bar_look,
                companion,
                hovered,
                exclude_from_capture,
                demo_mode,
                polishing,
                clean_stream,
                rich_gear,
                quiet_mode,
                sounds,
                #[cfg(any(windows, target_os = "macos"))]
                applied_capture_exclusion,
                #[cfg(target_os = "macos")]
                macos_configured_win,
                ..Self::default()
            };
        }
        self.animated = animated;
        self.tick_companion(card, t, level, animated);
        if !card.recording {
            self.energy = 0.0;
            self.levels = [0.0; 5];
            self.last_frame = None;
            return;
        }
        if !animated {
            self.energy = 0.0;
            self.levels = [0.0; 5];
            self.last_frame = None;
            self.anim.step(self.style, 0.0, 0.0, false);
            return;
        }
        self.levels.rotate_left(1);
        self.levels[4] = if level.is_finite() {
            level.max(0.0)
        } else {
            0.0
        };
        let elapsed = self
            .last_frame
            .replace(t)
            .map_or(0.016, |last| (t - last).clamp(0.0, 0.05)) as f32;
        self.energy = smooth_voice(self.energy, &self.levels, elapsed);
        self.anim.step(self.style, self.energy, elapsed, animated);
    }

    pub fn use_regular_recording_design(
        &mut self,
        card: &Card<'_>,
        dodge: bool,
    ) {
        // A redesign's bar stays in place while it tidies up and says it is done.
        let stays = self.bar_look.is_some() || (card.recording && !self.polishing);
        self.set_recording_card(stays && !card.recovery);
        if let Some(edge) = &mut self.recording_card {
            edge.set_dodge(dodge);
        }
    }

    fn set_recording_card(&mut self, enabled: bool) {
        if enabled {
            self.recording_card.get_or_insert_with(recording_card::RecordingCard::default);
        } else {
            self.recording_card = None;
        }
    }

    pub fn show_recording_viewport(
        &mut self,
        ctx: &egui::Context,
        card: &Card<'_>,
        anchor: isize,
        t: f64,
        animated: bool,
    ) -> Action {
        let title = self.window_title();
        let work = work_area_size(ctx, anchor);
        let size = if let Some(edge) = &self.recording_card {
            self.companion_size(work).unwrap_or_else(|| edge.size_for(work, self.rich_gear))
        } else {
            self.size(ctx, work, card)
        };
        let action = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("draftr-lantern"),
            egui::ViewportBuilder::default()
                .with_title(&title)
                .with_inner_size(size)
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_resizable(false)
                .with_taskbar(false)
                .with_active(false)
                .with_visible(false),
            |ctx, class| {
                if class == egui::ViewportClass::Embedded {
                    return Action::None;
                }
                let _ak_focus_guard = crate::ui::AccessKitFocusGuard::new(ctx);
                let pointer_down = ctx.input(|i| i.pointer.primary_down());
                if !self.show_without_focus(
                        &title, anchor, ctx.pixels_per_point(), card.recording,
                        card.recovery, t, animated, pointer_down,
                    )
                {
                    return Action::None;
                }
                ctx.request_repaint_after(self.repaint_delay(card.recording));
                if self.recording_card.is_some() {
                    self.draw_recording_card(ctx, card, t)
                } else {
                    let action = self.draw(ctx, card, t, false);
                    self.restyle(ctx);
                    action
                }
            },
        );
        ctx.request_repaint_after(self.repaint_delay(card.recording));
        action
    }

    /// Gives the cards that both redesigns share with Original the redesign's corners.
    pub fn restyle(&self, ctx: &egui::Context) {
        if let Some(bar) = self.bar_look {
            crate::look::restyle(ctx, bar.look);
        }
    }

    pub fn size(&mut self, ctx: &egui::Context, work: egui::Vec2, card: &Card<'_>) -> egui::Vec2 {
        let width = WIDTH.min((work.x - MARGIN * 2.0).max(1.0));
        let available = (work.y - MARGIN * 2.0).max(1.0);
        let header = if card.recording || self.polishing { HEADER } else { 0.0 };
        let height = if card.text.is_empty() {
            (header + FOOTER).min(available)
        } else {
            let max_width = (width - 38.0).max(1.0);
            let text_height = ctx.fonts(|fonts| {
                fonts
                    .layout(card.text.to_owned(), transcript_font(), TEXT, max_width)
                    .size()
                    .y
            });
            fitted_height(
                text_height,
                available,
                if card.recording || self.polishing { self.height } else { 0.0 },
                header,
            )
        };
        self.height = height;
        vec2(width, height)
    }

    pub fn draw(&self, ctx: &egui::Context, card: &Card<'_>, t: f64, demo: bool) -> Action {
        let mut action = Action::None;
        let pal = LanternPalette::resolve(self.theme_palette, self.high_contrast);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let full = ui.max_rect();
            let painter = ui.painter().clone();
            let rect = if demo {
                if let Some(tp) = self.theme_palette.filter(|p| p.textured && !self.high_contrast) {
                    painter.rect_filled(full, 0.0, tp.bg);
                    crate::ui::widgets::paint_canvas_grid(&painter, full, &tp);
                    let card_rect = full.shrink2(vec2(32.0, 32.0));
                    painter.extend(crate::ui::widgets::dual_card_shadows(
                        &tp,
                        card_rect,
                        egui::CornerRadius::same(CARD_RADIUS as u8),
                    ));
                    card_rect
                } else {
                    full.shrink(1.0)
                }
            } else {
                full.shrink(1.0)
            };
            let dent = if demo || card.recovery || !card.recording { None } else { self.avoid.active_dent(rect) };
            let contour = draw_card_surface(&painter, rect, dent, &pal);
            if dent.is_none() && !self.high_contrast {
                if let Some(tp) = self.theme_palette {
                    if tp.motif == crate::theme::CanvasMotif::LiquidLightShow {
                        crate::ui::widgets::paint_prism_lantern_accent(&painter, rect);
                    } else if tp.tactile_3d {
                        crate::ui::widgets::paint_tactile_lantern_craft(&painter, rect, &tp);
                    }
                }
            }

            let header = if card.recording || self.polishing { HEADER } else { 0.0 };
            let footer_top = rect.bottom() - FOOTER;
            if self.polishing {
                let icon_center = rect.left_top() + vec2(14.0 + 26.0, 6.0 + 42.0);
                let green = self.theme_palette.map_or(Color32::from_rgb(74, 222, 128), |tp| tp.green);
                let amber = self.theme_palette.map_or(Color32::from_rgb(245, 178, 73), |tp| tp.amber);
                let amber_aa = crate::theme::Palette::ensure_text_aa(amber, pal.bg, pal.text);
                crate::matrix_polish::paint_polishing_icon(
                    &painter,
                    icon_center,
                    15.0,
                    crate::matrix_polish::PolishVisualPhase::Polishing,
                    t,
                    green,
                    amber_aa,
                );
                let x = icon_center.x + 28.0;
                let header_clip = Rect::from_min_max(
                    pos2(x, rect.top()),
                    pos2((rect.right() - 14.0).max(x), rect.top() + header),
                );
                let hp = painter.with_clip_rect(header_clip);
                hp.text(
                    pos2(x, icon_center.y - 6.0),
                    Align2::LEFT_BOTTOM,
                    "Polishing...",
                    FontId::new(16.0, FontFamily::Name("humanist".into())),
                    amber_aa,
                );
                hp.text(
                    pos2(x, icon_center.y - 2.0),
                    Align2::LEFT_TOP,
                    "Local AI · pasting instantly when ready",
                    FontId::proportional(13.0),
                    pal.muted,
                );
            } else if card.recording {
                let center = rect.left_top() + vec2(14.0 + 42.0, 6.0 + 42.0);
                let voice_pal = pal.voice_palette(self.theme_palette, self.high_contrast);
                self.anim.draw(
                    &painter,
                    center,
                    84.0,
                    self.style,
                    self.energy,
                    t as f32,
                    self.animated,
                    &voice_pal,
                );
                let x = center.x + 54.0;
                let status_heading = if card.status.is_empty() {
                    "Listening"
                } else {
                    card.status
                };
                painter.text(pos2(x, center.y - 6.0), Align2::LEFT_BOTTOM, status_heading, FontId::new(16.0, FontFamily::Name("humanist".into())), pal.text);
                painter.text(pos2(x, center.y - 2.0), Align2::LEFT_TOP, card.caption, FontId::proportional(13.0), pal.muted);
            }
            if !card.text.is_empty() && footer_top > rect.top() + header + 10.0 {
                let x_range = contour
                    .as_deref()
                    .and_then(|pts| horizontal_span_at_y(pts, footer_top))
                    .unwrap_or_else(|| rect.x_range());
                painter.hline(x_range, footer_top, Stroke::new(1.0_f32, pal.border));
                let body = Rect::from_min_max(rect.left_top() + vec2(16.0, header + 6.0), pos2(rect.right() - 16.0, footer_top - 8.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    ui.set_clip_rect(body);
                    ui.set_height(body.height());
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.spacing_mut().scroll.bar_width = 4.0;
                    egui::ScrollArea::vertical()
                        .id_salt(("lantern-text", card.generation))
                        .max_height(body.height())
                        .stick_to_bottom(!card.recovery)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.polishing {
                                let amber = self.theme_palette.map_or(Color32::from_rgb(245, 178, 73), |tp| tp.amber);
                                let amber_aa = crate::theme::Palette::ensure_text_aa(amber, pal.bg, pal.text);
                                let mut job = egui::text::LayoutJob::default();
                                let spans = crate::matrix_polish::build_surgical_spans(card.text, &self.clean_stream, t);
                                for span in spans {
                                    let fmt = if span.scrambling {
                                        egui::TextFormat {
                                            font_id: FontId::monospace(14.5),
                                            color: amber_aa,
                                            ..Default::default()
                                        }
                                    } else {
                                        egui::TextFormat {
                                            font_id: transcript_font(),
                                            color: pal.text,
                                            ..Default::default()
                                        }
                                    };
                                    job.append(&span.text, 0.0, fmt);
                                }
                                ui.add(egui::Label::new(job).wrap().selectable(false));
                            } else {
                                ui.add(egui::Label::new(egui::RichText::new(card.text).font(transcript_font()).color(pal.text)).wrap().selectable(false));
                            }
                        });
                });
            }

            let footer_y = rect.bottom() - 24.0;
            if card.recording {
                painter.text(pos2(rect.left() + 14.0, footer_y), Align2::LEFT_CENTER, "Draftr", FontId::new(13.0, FontFamily::Name("humanist".into())), pal.muted);
                let button_rect = cancel_button_rect(rect);
                if ui.rect_contains_pointer(button_rect) {
                    painter.rect_filled(button_rect, 7.0, pal.chip_bg);
                }
                let button = ui
                    .put(button_rect, egui::Button::new(egui::RichText::new("Cancel").size(13.0).color(pal.text)).frame(false))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Cancel recording (Esc)");
                if !demo && clicked_cancel_for_recording(ctx, ui, &button, card.generation) {
                    action = Action::Cancel;
                }
            } else if card.recovery {
                let footer_label = if card.status == "Screen Assistant" {
                    "Screen Assistant"
                } else {
                    "Kept · Ready to copy"
                };
                let dismiss_rect = Rect::from_min_size(pos2(rect.right() - 36.0, footer_y - 13.0), vec2(26.0, 26.0));
                let lab_rect = card.show_lab_action.then(|| {
                    Rect::from_min_size(pos2(dismiss_rect.left() - 62.0, footer_y - 13.0), vec2(58.0, 26.0))
                });
                let copy_anchor_left = lab_rect.map_or(dismiss_rect.left(), |r| r.left());
                let copy_rect = Rect::from_min_size(pos2(copy_anchor_left - 58.0, footer_y - 13.0), vec2(54.0, 26.0));
                let stop_rect = (card.status == "Screen Assistant" && card.speaking).then(|| {
                    Rect::from_min_size(pos2(copy_rect.left() - 56.0, footer_y - 13.0), vec2(52.0, 26.0))
                });
                let label_right = stop_rect.map_or(copy_rect.left(), |r| r.left());
                let mut label_left = rect.left() + 14.0;
                if card.status == "Screen Assistant" && card.show_lab_action {
                    let center = pos2(rect.left() + 24.0, footer_y);
                    let gear = ui.interact(
                        Rect::from_center_size(center, Vec2::splat(30.0)),
                        ui.id().with("assistant_settings"),
                        egui::Sense::click(),
                    ).on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Screen Assistant settings");
                    gear.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Screen Assistant settings"));
                    if gear.hovered() || gear.has_focus() {
                        painter.circle_filled(center, 15.0, pal.chip_bg);
                    }
                    recording_card::draw_gear(&painter, center, &pal);
                    if gear.clicked() {
                        action = Action::AssistantSettings;
                    }
                    label_left += 32.0;
                }
                let label_clip = Rect::from_min_max(
                    pos2(label_left, footer_top),
                    pos2((label_right - 6.0).max(label_left), rect.bottom()),
                );
                painter.with_clip_rect(label_clip).text(
                    pos2(label_left, footer_y),
                    Align2::LEFT_CENTER,
                    footer_label,
                    FontId::proportional(12.5),
                    pal.accent,
                );
                let stop_btn = stop_rect.map(|rect| {
                    ui.put(
                        rect,
                        egui::Button::new(egui::RichText::new("Stop").size(12.0).color(pal.text))
                            .fill(pal.chip_bg)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .corner_radius(egui::CornerRadius::same(7)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Stop spoken reply (Esc)")
                });
                let copy_tip = if card.status == "Screen Assistant" {
                    "Copy answer to clipboard"
                } else {
                    "Copy recovered dictation to clipboard"
                };
                let dismiss_tip = if card.status == "Screen Assistant" {
                    "Dismiss Screen Assistant card"
                } else {
                    "Dismiss recovery card"
                };
                let copy_btn = ui
                    .put(
                        copy_rect,
                        egui::Button::new(egui::RichText::new("Copy").size(12.5).strong().color(pal.accent_fg))
                            .fill(pal.accent)
                            .corner_radius(egui::CornerRadius::same(7)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(copy_tip);
                let lab_btn = lab_rect.map(|rect| {
                    ui.put(
                        rect,
                        egui::Button::new(egui::RichText::new("to Lab").size(12.0).color(pal.text))
                            .fill(pal.chip_bg)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .corner_radius(egui::CornerRadius::same(7)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Open in Prompt Lab")
                });
                let dismiss_btn = ui
                    .allocate_rect(dismiss_rect, egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(dismiss_tip);
                let c = dismiss_rect.center();
                let d = 4.0_f32;
                let cross_color = if dismiss_btn.hovered() { pal.text } else { pal.muted };
                painter.line_segment(
                    [pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)],
                    Stroke::new(1.5_f32, cross_color),
                );
                painter.line_segment(
                    [pos2(c.x + d, c.y - d), pos2(c.x - d, c.y + d)],
                    Stroke::new(1.5_f32, cross_color),
                );
                if stop_btn.as_ref().is_some_and(egui::Response::clicked) {
                    action = Action::StopSpeech;
                } else if copy_btn.clicked() {
                    action = Action::Copy;
                } else if lab_btn.as_ref().is_some_and(egui::Response::clicked) {
                    action = Action::SendToLab;
                } else if dismiss_btn.clicked() {
                    action = Action::Dismiss;
                }
            } else {
                let draftr_clip = Rect::from_min_max(
                    pos2(rect.left() + 14.0, footer_top),
                    pos2((rect.left() + 90.0).min(rect.right()), rect.bottom()),
                );
                painter.with_clip_rect(draftr_clip).text(
                    pos2(rect.left() + 14.0, footer_y),
                    Align2::LEFT_CENTER,
                    "Draftr",
                    FontId::new(13.0, FontFamily::Name("humanist".into())),
                    pal.muted,
                );
                let status_clip = Rect::from_min_max(
                    pos2((rect.left() + 94.0).min(rect.right() - 14.0), footer_top),
                    pos2(rect.right() - 14.0, rect.bottom()),
                );
                painter.with_clip_rect(status_clip).text(
                    pos2(rect.right() - 14.0, footer_y),
                    Align2::RIGHT_CENTER,
                    card.status,
                    FontId::proportional(13.0),
                    pal.muted,
                );
            }
        });
        action
    }

    /// Reserve just one scrollable transcript. Revealing another item must not
    /// change the window size or lay out private text from collapsed items.
    pub fn size_recovery_stack(
        &mut self,
        _ctx: &egui::Context,
        work: egui::Vec2,
        items: &[RecoveryItem],
    ) -> egui::Vec2 {
        let width = WIDTH.min((work.x - MARGIN * 2.0).max(1.0));
        let count = items.len().min(MAX_RECOVERY_STACK);
        let height = if count == 0 {
            FOOTER
        } else {
            STACK_HEADER + STACK_EXPANDED + (count - 1) as f32 * STACK_COLLAPSED + 2.0
        };
        self.height = height.min((work.y - MARGIN * 2.0).max(1.0));
        vec2(width, self.height)
    }

    /// The floating card never dodges. Home owns bulk review and confirmation.
    pub fn draw_recovery_stack(
        &self,
        ctx: &egui::Context,
        card: &RecoveryCard<'_>,
        demo: bool,
    ) -> RecoveryAction {
        let mut action = RecoveryAction::None;
        let pal = LanternPalette::resolve(self.theme_palette, self.high_contrast);
        let visible = &card.items[..card.items.len().min(MAX_RECOVERY_STACK)];
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect().shrink(1.0);
            let painter = ui.painter().clone();
            let _ = draw_card_surface(&painter, rect, None, &pal);
            if visible.is_empty() {
                return;
            }

            let left = rect.left() + 14.0;
            let right = rect.right() - 14.0;
            let button = |ui: &mut egui::Ui, x, y: f32, w, name: &str, primary: bool, event: RecoveryAction| {
                let bounds = Rect::from_min_size(pos2(x, y - 16.0), vec2(w, 32.0));
                let (fg, bg) = if primary { (pal.accent_fg, pal.accent) } else { (pal.text, pal.chip_bg) };
                let id = egui::Id::new((card.generation, event, name));
                let response = ui.push_id(id, |ui| {
                    ui.put(bounds, egui::Button::new(egui::RichText::new(name).size(13.5).color(fg))
                        .fill(bg)
                        .stroke(Stroke::new(1.0_f32, if primary { pal.accent } else { pal.border }))
                        .corner_radius(7))
                }).inner.on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.hovered() || response.has_focus() {
                    painter.rect_stroke(bounds, 7, Stroke::new(1.5_f32, fg), StrokeKind::Inside);
                }
                // A changed row or action under a held pointer must not receive the release.
                !demo && (clicked_cancel_for_recording(ctx, ui, &response, id.value())
                    || (response.clicked() && !ui.input(|i| i.pointer.any_released())))
            };

            let header_y = rect.top() + STACK_HEADER * 0.5;
            let total = card.total.max(visible.len());
            if rect.width() >= 300.0 {
                painter.text(
                    pos2(left, header_y), Align2::LEFT_CENTER,
                    format!("{} of {total} shown", visible.len()),
                    FontId::proportional(14.0), pal.text,
                );
            }
            if button(ui, (right - 138.0).max(left), header_y, 138.0, "Review on Home", false, RecoveryAction::Review) {
                action = RecoveryAction::Review;
            }
            if rect.width() >= 352.0 && button(ui, right - 208.0, header_y, 60.0, "Hide", false, RecoveryAction::Hide) {
                action = RecoveryAction::Hide;
            }
            // Retain a safe route to Home even in a temporarily clipped viewport.
            let mut top = rect.top() + STACK_HEADER;
            let expanded_h = rect.bottom() - top - (visible.len() - 1) as f32 * STACK_COLLAPSED;
            if rect.width() < 318.0 || expanded_h < 88.0 {
                return;
            }
            for item in visible {
                painter.hline(left..=right, top, Stroke::new(1.0_f32, pal.border));
                if card.expanded != Some(item.id) {
                    let center = top + STACK_COLLAPSED * 0.5;
                    let label_rect = Rect::from_min_max(pos2(left, top), pos2(right - 92.0, top + STACK_COLLAPSED));
                    ui.put(label_rect, egui::Label::new(egui::RichText::new(&item.label).size(13.5).color(pal.muted))
                        .selectable(false).truncate());
                    let reveal = RecoveryAction::Reveal(item.id);
                    if button(ui, right - 80.0, center, 80.0, "Reveal", false, reveal) {
                        action = reveal;
                    }
                    top += STACK_COLLAPSED;
                    continue;
                }

                let bottom = top + expanded_h;
                let body = Rect::from_min_max(pos2(left, top + 7.0), pos2(right, bottom - 48.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    ui.set_clip_rect(body);
                    ui.set_height(body.height());
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.spacing_mut().scroll.bar_width = 4.0;
                    egui::ScrollArea::vertical()
                        .id_salt(("lantern-recovery-item", card.generation, item.id))
                        .max_height(body.height())
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(&item.label)
                                .size(13.5).strong().color(pal.recovery_label(self.theme_palette, self.high_contrast)))
                                .wrap().selectable(false));
                            ui.add(egui::Label::new(egui::RichText::new(&item.text)
                                .font(transcript_font()).color(pal.text)).wrap().selectable(false));
                        });
                });

                let y = bottom - 24.0;
                let more = RecoveryAction::More(item.id);
                if card.more == Some(item.id) {
                    let writing = RecoveryAction::SendToLab(item.id);
                    let remove = RecoveryAction::Dismiss(item.id);
                    if button(ui, left, y, 62.0, "Back", false, more) {
                        action = more;
                    }
                    if card.show_lab_action && button(ui, left + 70.0, y, 124.0, "Move to Writing", false, writing) {
                        action = writing;
                    }
                    if button(ui, right - 86.0, y, 86.0, "Remove…", false, remove) {
                        action = remove;
                    }
                } else {
                    let (label, width, primary) = if card.pending {
                        ("Resolve clipboard", 142.0, RecoveryAction::ResolveClipboard)
                    } else {
                        ("Copy", 78.0, RecoveryAction::Copy(item.id))
                    };
                    if button(ui, left, y, width, label, true, primary) {
                        action = primary;
                    }
                    if button(ui, left + width + 8.0, y, 72.0, "More", false, more) {
                        action = more;
                    }
                    if !card.pending && card.copied == Some(item.id) {
                        painter.text(
                            pos2(right, y), Align2::RIGHT_CENTER, "Copied · still kept",
                            FontId::proportional(13.0), pal.text,
                        );
                    }
                }
                top = bottom;
            }
        });
        action
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_without_focus(
        &mut self,
        _title: &str,
        _anchor: isize,
        _scale: f32,
        _recording: bool,
        _recovery: bool,
        _t: f64,
        _animated: bool,
        _pointer_down: bool,
    ) -> bool {
        #[cfg(windows)]
        {
            let edge = if (_recording || self.bar_look.is_some()) && !_recovery {
                self.recording_card.as_mut()
            } else {
                None
            };
            if let Some((hwnd, hovered)) = protected_window_with_avoidance(
                _title,
                _anchor,
                _scale,
                &mut self.avoid,
                edge,
                _recording,
                _recovery,
                _t,
                _animated,
                _pointer_down,
            ) {
                self.hovered = hovered;
                let bar = self.recording_card.as_ref().and(self.bar_look);
                self.shadow.update(hwnd, bar.map(|b| (_scale, b.look)));
                let want_exclude = self.effective_exclude_from_capture();
                let shadow_hwnd = self.shadow.hwnd as isize;
                if self.applied_capture_exclusion != Some(want_exclude) {
                    if want_exclude || self.applied_capture_exclusion == Some(true) {
                        let _ = crate::winput::set_window_exclude_from_capture(
                            hwnd as isize,
                            want_exclude,
                        );
                        if shadow_hwnd != 0 {
                            let _ = crate::winput::set_window_exclude_from_capture(
                                shadow_hwnd,
                                want_exclude,
                            );
                        }
                    }
                    self.applied_capture_exclusion = Some(want_exclude);
                    self.last_excluded_shadow_hwnd = if want_exclude { shadow_hwnd } else { 0 };
                } else if want_exclude
                    && shadow_hwnd != 0
                    && self.last_excluded_shadow_hwnd != shadow_hwnd
                {
                    let _ = crate::winput::set_window_exclude_from_capture(shadow_hwnd, true);
                    self.last_excluded_shadow_hwnd = shadow_hwnd;
                }
                return true;
            }
            self.hovered = false;
            self.applied_capture_exclusion = None;
            self.last_excluded_shadow_hwnd = 0;
            self.shadow = native_shadow::Shadow::default();
        }
        #[cfg(target_os = "macos")]
        {
            let prev_configured = self.macos_configured_win;
            if let Some(info) = crate::macos::prepare_lantern_window(
                _title,
                _anchor,
                &mut self.macos_configured_win,
                _t > 0.0,
            ) {
                let just_configured = prev_configured != info.win_ptr;
                let want_exclude = self.effective_exclude_from_capture();
                if self.applied_capture_exclusion != Some(want_exclude) || just_configured {
                    crate::macos::set_lantern_capture_exclusion(info.win_ptr, want_exclude);
                    self.applied_capture_exclusion = Some(want_exclude);
                }
                let scale = _scale.max(0.5);
                let work_logical = Rect::from_min_max(
                    pos2(info.work.left, info.work.top),
                    pos2(info.work.right, info.work.bottom),
                );
                let card_logical = vec2(info.width.max(1.0), info.height.max(1.0));
                let cursor_logical = info.cursor.map(|(x, y)| pos2(x, y));
                let target_logical = if (_recording || self.bar_look.is_some()) && !_recovery {
                    if let Some(preview) = self.recording_card.as_mut() {
                        let primary_down = crate::macos::is_primary_mouse_down();
                        preview.place(
                            work_logical,
                            card_logical,
                            scale,
                            cursor_logical,
                            _t,
                            _animated,
                            primary_down,
                        )
                    } else {
                        self.avoid.step_interactive(
                            work_logical,
                            card_logical,
                            scale,
                            cursor_logical,
                            _recording,
                            _recovery,
                            _t,
                            _animated,
                            _pointer_down,
                        )
                    }
                } else {
                    self.avoid.step_interactive(
                        work_logical,
                        card_logical,
                        scale,
                        cursor_logical,
                        _recording,
                        _recovery,
                        _t,
                        _animated,
                        _pointer_down,
                    )
                };
                self.hovered = cursor_logical
                    .is_some_and(|c| Rect::from_min_size(target_logical, card_logical).contains(c));
                return crate::macos::position_and_show_lantern_window(
                    &info,
                    target_logical.x,
                    target_logical.y,
                    just_configured,
                );
            }
            self.hovered = false;
            self.applied_capture_exclusion = None;
            self.macos_configured_win = 0;
        }
        self.hovered = false;
        false
    }
}

const AVOID_HALO: f32 = 44.0;
const AVOID_PUSH_DIST: f32 = 10.0;
const AVOID_MAX_DENT: f32 = 12.0;
const AVOID_DENT_SIGMA: f32 = 54.0;
const AVOID_RETURN_DELAY: f32 = 0.65;
const AVOID_RETURN_MARGIN: f32 = 48.0;
const AVOID_COOLDOWN: f32 = 0.35;
const AVOID_CALM_SPEED: f32 = 650.0;
const CARD_RADIUS: f32 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum DockSlot {
    #[default]
    Home,
    Left,
    Right,
    TopCenter,
}

#[derive(Clone, Copy, Debug)]
struct EdgeDent {
    center: Pos2,
    normal: Vec2,
    depth: f32,
}

#[derive(Default)]
struct Avoidance {
    custom_home: Option<Pos2>,
    slot: DockSlot,
    pos: Option<Pos2>,
    vel: Vec2,
    dent_depth: f32,
    dent_vel: f32,
    dent_point: Option<Pos2>,
    dent_normal: Vec2,
    pressure: f32,
    cooldown: f32,
    returning_home: bool,
    return_timer: f32,
    last_t: Option<f64>,
    last_cursor: Option<Pos2>,
    last_scale: Option<f32>,
    last_card_size: Option<Vec2>,
    cursor_near: bool,
}

impl Avoidance {
    fn needs_fast_frame(&self) -> bool {
        self.cursor_near
            || self.dent_depth > 0.1
            || self.dent_vel.abs() > 0.5
            || self.vel.length_sq() > 1.0
            || self.pressure > 0.01
            || self.cooldown > 0.0
            || self.returning_home
    }

    fn active_dent(&self, rect: Rect) -> Option<EdgeDent> {
        let center = self.dent_point?;
        let max_depth = max_dent_for_rect(rect);
        let depth = self.dent_depth.min(max_depth);
        (depth >= 0.15 && self.dent_normal.length_sq() > 0.5).then_some(EdgeDent {
            center,
            normal: self.dent_normal,
            depth,
        })
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        work: Rect,
        card_size: Vec2,
        scale: f32,
        cursor: Option<Pos2>,
        recording: bool,
        t: f64,
        animated: bool,
        pointer_down: bool,
    ) -> Pos2 {
        self.step_interactive(
            work,
            card_size,
            scale,
            cursor,
            recording,
            false,
            t,
            animated,
            pointer_down,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn step_interactive(
        &mut self,
        work: Rect,
        card_size: Vec2,
        scale: f32,
        cursor: Option<Pos2>,
        recording: bool,
        recovery: bool,
        t: f64,
        animated: bool,
        pointer_down: bool,
    ) -> Pos2 {
        let scale = scale.max(0.5);
        // Re-anchor cleanly and rescale cursor history if monitor DPI or UI zoom changes mid-session.
        if let Some(prev_scale) = self.last_scale {
            if (scale - prev_scale).abs() > 1e-3 {
                let ratio = prev_scale / scale;
                self.pos = Some(dock_origin(self.slot, work, card_size));
                if let Some(c) = &mut self.last_cursor {
                    *c = pos2(c.x * ratio, c.y * ratio);
                }
                self.vel = Vec2::ZERO;
            }
        }
        self.last_scale = Some(scale);

        // Keep the card pinned to its dock anchor when height/width changes (e.g. live
        // transcript growth or shrinking from a tall card to the 48px Working pill).
        if let Some(prev_size) = self.last_card_size {
            if (prev_size - card_size).length_sq() > 0.25 {
                if let Some(p) = &mut self.pos {
                    let dx = match self.slot {
                        DockSlot::Home | DockSlot::TopCenter => (prev_size.x - card_size.x) * 0.5,
                        DockSlot::Right => prev_size.x - card_size.x,
                        DockSlot::Left => 0.0,
                    };
                    let dy = match self.slot {
                        DockSlot::Home | DockSlot::Left | DockSlot::Right => prev_size.y - card_size.y,
                        DockSlot::TopCenter => 0.0,
                    };
                    p.x += dx;
                    p.y += dy;
                    p.x = p.x.clamp(work.left(), (work.right() - card_size.x).max(work.left()));
                    p.y = p.y.clamp(work.top(), (work.bottom() - card_size.y).max(work.top()));
                }
            }
        }
        self.last_card_size = Some(card_size);

        let home_pos = self.custom_home.unwrap_or_else(|| dock_origin(DockSlot::Home, work, card_size));
        let current_pos = *self.pos.get_or_insert(home_pos);

        // Separate true frame delta (for cursor velocity) from clamped spring delta,
        // and skip duplicate same-timestamp multi-pass frames cleanly.
        let raw_dt = match self.last_t {
            Some(prev) => (t - prev).max(0.0) as f32,
            None => 1.0 / 60.0,
        };
        if self.last_t.is_some() && raw_dt < 1e-4 {
            return current_pos;
        }
        self.last_t = Some(t);
        let dt = raw_dt.clamp(0.001, 0.05);
        self.cooldown = (self.cooldown - dt).max(0.0);

        let cursor_vel = match (cursor, self.last_cursor) {
            (Some(cur), Some(prev)) if raw_dt >= 1e-4 => (cur - prev) / raw_dt,
            _ => Vec2::ZERO,
        };
        self.last_cursor = cursor;

        let card_rect_screen = Rect::from_min_size(current_pos, card_size);
        let home_zone = Rect::from_min_size(home_pos, card_size).expand(AVOID_RETURN_MARGIN);
        let local_bounds = Rect::from_min_size(Pos2::ZERO, card_size).shrink(1.0);
        let max_dent = max_dent_for_rect(local_bounds);

        if self.returning_home
            && self.slot == DockSlot::Home
            && current_pos.distance(home_pos) < 2.0
            && self.vel.length() < 5.0
        {
            self.returning_home = false;
        }

        let mut target_dent = 0.0_f32;
        self.cursor_near = false;

        if recovery {
            // Stay settled in place while clickable recovery actions are shown so the card never dodges clicks.
            self.slot = DockSlot::Home;
            self.returning_home = false;
            self.pressure = 0.0;
            self.cooldown = 0.0;
            self.return_timer = 0.0;
            target_dent = 0.0;
        } else if let Some(cur) = cursor {
            let local_cur = pos2(cur.x - current_pos.x, cur.y - current_pos.y);
            let (sd, closest, outward) = rounded_rect_sdf(local_bounds, CARD_RADIUS, local_cur);
            self.cursor_near = sd < AVOID_HALO + 28.0;

            let speed = cursor_vel.length();
            let in_cancel_calm = recording
                && is_cancel_calm_approach(local_bounds, local_cur, cursor_vel, speed, pointer_down);

            // While returning Home, ignore a stationary bystander cursor outside home_zone
            // along the glide corridor so the card cannot ping-pong endlessly.
            let passive_bystander = self.returning_home
                && self.slot == DockSlot::Home
                && !home_zone.contains(cur)
                && speed < 40.0;

            if in_cancel_calm || passive_bystander {
                self.pressure = (self.pressure - dt * 8.0).max(0.0);
                target_dent = 0.0;
            } else if sd < AVOID_HALO && self.cooldown <= 0.0 {
                let prox = ((AVOID_HALO - sd) / (AVOID_HALO + 24.0)).clamp(0.0, 1.0);
                let smooth = prox * prox * (3.0 - 2.0 * prox);
                if animated {
                    target_dent = max_dent * smooth;
                    let (next_pt, next_n) = match self.dent_point {
                        Some(prev)
                            if self.dent_depth > 0.2
                                && self.dent_normal.dot(outward) >= 0.2
                                && prev.distance(closest) <= 80.0 =>
                        {
                            let blend = 1.0 - (-dt * 18.0).exp();
                            let mixed = pos2(
                                prev.x + (closest.x - prev.x) * blend,
                                prev.y + (closest.y - prev.y) * blend,
                            );
                            let (_, projected, proj_n) =
                                rounded_rect_sdf(local_bounds, CARD_RADIUS, mixed);
                            (projected, proj_n)
                        }
                        _ => (closest, outward),
                    };
                    self.dent_point = Some(next_pt);
                    self.dent_normal = next_n;
                }

                if sd <= AVOID_PUSH_DIST {
                    let pen = (AVOID_PUSH_DIST - sd).max(0.0);
                    let inward_speed = cursor_vel.dot(-outward).max(0.0);
                    let rate = (pen / 22.0).clamp(0.15, 2.6) * 4.2 + (inward_speed / 280.0).min(4.5);
                    self.pressure = (self.pressure + rate * dt).min(1.5);
                } else {
                    self.pressure = (self.pressure - dt * 5.0).max(0.0);
                }

                if self.pressure >= 1.0 {
                    let mut push_dir = -outward;
                    if speed > 60.0 {
                        push_dir += cursor_vel / speed;
                    }
                    if push_dir.length_sq() < 1e-4 {
                        push_dir = vec2(0.0, -1.0);
                    } else {
                        push_dir = push_dir.normalized();
                    }
                    let next_slot = pick_escape_slot(self.slot, work, card_size, home_pos, cur, push_dir);
                    if next_slot != self.slot {
                        let next_origin = if next_slot == DockSlot::Home { home_pos } else { dock_origin(next_slot, work, card_size) };
                        self.slot = next_slot;
                        self.returning_home = false;
                        self.pressure = 0.0;
                        self.cooldown = AVOID_COOLDOWN;
                        self.return_timer = 0.0;
                        target_dent = 0.0;
                        if animated {
                            let travel = next_origin - current_pos;
                            if travel.length_sq() > 1.0 {
                                self.vel += travel.normalized() * 240.0;
                            }
                        } else {
                            self.pos = Some(next_origin);
                            self.vel = Vec2::ZERO;
                            self.dent_depth = 0.0;
                            self.dent_vel = 0.0;
                            self.dent_point = None;
                            self.dent_normal = Vec2::ZERO;
                            return next_origin;
                        }
                    }
                }
            } else {
                self.pressure = (self.pressure - dt * 5.0).max(0.0);
            }

            // Return home once the cursor leaves the home zone for AVOID_RETURN_DELAY.
            if self.slot != DockSlot::Home {
                if home_zone.contains(cur) || card_rect_screen.expand(16.0).contains(cur) {
                    self.return_timer = 0.0;
                } else {
                    self.return_timer += dt;
                    if self.return_timer >= AVOID_RETURN_DELAY {
                        self.slot = DockSlot::Home;
                        self.returning_home = true;
                        self.cooldown = AVOID_COOLDOWN;
                        self.return_timer = 0.0;
                        self.pressure = 0.0;
                    }
                }
            } else {
                self.return_timer = 0.0;
            }
        } else {
            self.pressure = (self.pressure - dt * 5.0).max(0.0);
            // If cursor position is unavailable (e.g. UAC desktop), still return home cleanly.
            if self.slot != DockSlot::Home {
                self.return_timer += dt;
                if self.return_timer >= AVOID_RETURN_DELAY {
                    self.slot = DockSlot::Home;
                    self.returning_home = true;
                    self.cooldown = AVOID_COOLDOWN;
                    self.return_timer = 0.0;
                }
            }
        }

        let target_pos = if self.slot == DockSlot::Home { home_pos } else { dock_origin(self.slot, work, card_size) };
        let mut pos = self.pos.unwrap_or(target_pos);
        if animated {
            step_spring(&mut pos.x, &mut self.vel.x, target_pos.x, 16.0, 0.88, dt);
            step_spring(&mut pos.y, &mut self.vel.y, target_pos.y, 16.0, 0.88, dt);
            step_spring(&mut self.dent_depth, &mut self.dent_vel, target_dent, 24.0, 0.80, dt);
            self.dent_depth = self.dent_depth.clamp(0.0, max_dent);
            if self.dent_depth < 0.05 && target_dent <= 0.0 {
                self.dent_depth = 0.0;
                self.dent_vel = 0.0;
                self.dent_point = None;
                self.dent_normal = Vec2::ZERO;
            }
        } else {
            pos = target_pos;
            self.vel = Vec2::ZERO;
            self.dent_depth = 0.0;
            self.dent_vel = 0.0;
            self.dent_point = None;
            self.dent_normal = Vec2::ZERO;
            self.returning_home = false;
        }
        // Keep the window strictly within the work area and zero velocity against bounds.
        let min_x = work.left();
        let max_x = (work.right() - card_size.x).max(min_x);
        let min_y = work.top();
        let max_y = (work.bottom() - card_size.y).max(min_y);
        let clamped_x = pos.x.clamp(min_x, max_x);
        let clamped_y = pos.y.clamp(min_y, max_y);
        if (clamped_x - pos.x).abs() > 1e-4 {
            self.vel.x = 0.0;
        }
        if (clamped_y - pos.y).abs() > 1e-4 {
            self.vel.y = 0.0;
        }
        pos = pos2(clamped_x, clamped_y);
        self.pos = Some(pos);
        pos
    }
}

fn is_cancel_calm_approach(
    local_bounds: Rect,
    local_cur: Pos2,
    cursor_vel: Vec2,
    speed: f32,
    pointer_down: bool,
) -> bool {
    let cancel_rect = cancel_button_rect(local_bounds);
    if cancel_rect.expand(12.0).contains(local_cur) {
        return true;
    }
    if speed >= AVOID_CALM_SPEED && !pointer_down {
        return false;
    }
    // Calm entry from the right or bottom past AVOID_HALO into Cancel.
    if local_cur.x >= cancel_rect.left() - 18.0
        && local_cur.x <= local_bounds.right() + AVOID_HALO + 4.0
        && local_cur.y >= cancel_rect.top() - 18.0
        && local_cur.y <= local_bounds.bottom() + AVOID_HALO + 4.0
    {
        return true;
    }
    // Calm vertical/diagonal approach from above down the Cancel column.
    let in_top_corridor = local_cur.x >= cancel_rect.left() - 22.0
        && local_cur.x <= local_bounds.right() + AVOID_HALO + 4.0
        && local_cur.y >= local_bounds.top() - AVOID_HALO - 4.0
        && local_cur.y <= cancel_rect.bottom() + 18.0;
    if in_top_corridor {
        let to_cancel = cancel_rect.center() - local_cur;
        let moving_toward_cancel = speed > 15.0 && cursor_vel.dot(to_cancel) > 0.0;
        if moving_toward_cancel || pointer_down {
            return true;
        }
    }
    false
}

fn cancel_button_rect(rect: Rect) -> Rect {
    let footer_y = rect.bottom() - 24.0;
    Rect::from_min_size(pos2(rect.right() - 80.0, footer_y - 14.0), vec2(66.0, 28.0))
}

fn max_dent_for_rect(rect: Rect) -> f32 {
    AVOID_MAX_DENT
        .min((rect.height() * 0.22).max(0.0))
        .min((rect.width() * 0.14).max(0.0))
}

fn dock_origin(slot: DockSlot, work: Rect, card_size: Vec2) -> Pos2 {
    let home_x = (work.left() + (work.width() - card_size.x) * 0.5).max(work.left());
    let home_y = (work.bottom() - MARGIN - card_size.y).max(work.top());
    match slot {
        DockSlot::Home => pos2(home_x, home_y),
        DockSlot::Left => pos2(work.left() + MARGIN, home_y),
        DockSlot::Right => pos2((work.right() - MARGIN - card_size.x).max(work.left()), home_y),
        DockSlot::TopCenter => pos2(home_x, (work.top() + MARGIN).min(home_y)),
    }
}

fn pick_escape_slot(
    current: DockSlot,
    work: Rect,
    card_size: Vec2,
    home: Pos2,
    cursor: Pos2,
    push_dir: Vec2,
) -> DockSlot {
    let origin_for = |slot| if slot == DockSlot::Home { home } else { dock_origin(slot, work, card_size) };
    let home_rect = Rect::from_min_size(home, card_size);
    let current_rect = Rect::from_min_size(origin_for(current), card_size);

    let is_clear = |slot: DockSlot| -> bool {
        if slot == current {
            return false;
        }
        let origin = origin_for(slot);
        let r = Rect::from_min_size(origin, card_size);
        if r.expand(36.0).contains(cursor) {
            return false;
        }
        // Require real separation from the current slot so narrow monitors don't stall in place.
        !r.intersects(current_rect.shrink(24.0))
    };

    if current == DockSlot::Home {
        let horiz_push = push_dir.x.abs() > push_dir.y.abs() * 1.15;
        if horiz_push {
            let preferred = if push_dir.x >= 0.0 { DockSlot::Right } else { DockSlot::Left };
            let r = Rect::from_min_size(dock_origin(preferred, work, card_size), card_size);
            if is_clear(preferred) && !r.intersects(home_rect.expand(24.0)) {
                return preferred;
            }
        }
        if is_clear(DockSlot::TopCenter) {
            return DockSlot::TopCenter;
        }
    }

    // Fallback: pick whichever clear dock slot is farthest from the cursor.
    [DockSlot::TopCenter, DockSlot::Left, DockSlot::Right, DockSlot::Home]
        .into_iter()
        .filter(|&slot| is_clear(slot))
        .max_by(|&a, &b| {
            let da = Rect::from_min_size(origin_for(a), card_size)
                .center()
                .distance_sq(cursor);
            let db = Rect::from_min_size(origin_for(b), card_size)
                .center()
                .distance_sq(cursor);
            da.total_cmp(&db)
        })
        .unwrap_or(current)
}

/// Analytical damped harmonic oscillator (Ryan Juckett's formulation).
/// Unconditionally stable for any frame delta.
fn step_spring(pos: &mut f32, vel: &mut f32, target: f32, omega: f32, zeta: f32, dt: f32) {
    crate::lantern_anim::step_spring_with_snap(pos, vel, target, omega, zeta, dt, 0.05, 0.5);
}

/// Signed distance, closest boundary point, and outward unit normal for a rounded rectangle.
fn rounded_rect_sdf(rect: Rect, radius: f32, p: Pos2) -> (f32, Pos2, Vec2) {
    let center = rect.center();
    let half = rect.size() * 0.5;
    let r = radius.min(half.x).min(half.y).max(0.0);
    let inner = vec2((half.x - r).max(0.0), (half.y - r).max(0.0));
    let rel = p - center;
    let q = vec2(rel.x.abs() - inner.x, rel.y.abs() - inner.y);

    let sx = if rel.x < 0.0 { -1.0 } else { 1.0 };
    let sy = if rel.y < 0.0 { -1.0 } else { 1.0 };

    if q.x > 0.0 && q.y > 0.0 {
        let len = q.length();
        let sd = len - r;
        let n = vec2(sx * q.x / len, sy * q.y / len);
        let corner = center + vec2(sx * inner.x, sy * inner.y);
        (sd, corner + n * r, n)
    } else if q.x > q.y {
        let sd = q.x - r;
        let n = vec2(sx, 0.0);
        let clamped_y = rel.y.clamp(-inner.y, inner.y);
        (sd, center + vec2(sx * half.x, clamped_y), n)
    } else {
        let sd = q.y - r;
        let n = vec2(0.0, sy);
        let clamped_x = rel.x.clamp(-inner.x, inner.x);
        (sd, center + vec2(clamped_x, sy * half.y), n)
    }
}

fn draw_card_surface(
    painter: &egui::Painter,
    rect: Rect,
    dent: Option<EdgeDent>,
    pal: &LanternPalette,
) -> Option<Vec<Pos2>> {
    let Some(dent) = dent else {
        painter.rect_filled(rect, CARD_RADIUS, pal.bg);
        painter.rect_stroke(rect, CARD_RADIUS, Stroke::new(1.0_f32, pal.border), StrokeKind::Inside);
        return None;
    };
    let points = deformed_rounded_rect_points(rect, CARD_RADIUS, dent);
    let triangles = triangulate_simple_polygon(&points);
    if points.len() < 3 || triangles.is_empty() {
        painter.rect_filled(rect, CARD_RADIUS, pal.bg);
        painter.rect_stroke(rect, CARD_RADIUS, Stroke::new(1.0_f32, pal.border), StrokeKind::Inside);
        return None;
    }
    let mut mesh = egui::Mesh::default();
    for &pt in &points {
        mesh.colored_vertex(pt, pal.bg);
    }
    for [a, b, c] in triangles {
        mesh.add_triangle(a, b, c);
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::closed_line(points.clone(), Stroke::new(1.0_f32, pal.border)));
    Some(points)
}

/// Ear-clipping triangulation for a clockwise (screen-space Y-down) simple polygon.
/// Guarantees exact fill without folded triangles even for concave dents on high-aspect pills.
fn triangulate_simple_polygon(points: &[Pos2]) -> Vec<[u32; 3]> {
    fn cross(a: Pos2, b: Pos2, c: Pos2) -> f32 {
        (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
    }

    fn point_in_triangle(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> bool {
        let c1 = cross(a, b, p);
        let c2 = cross(b, c, p);
        let c3 = cross(c, a, p);
        c1 >= -1e-4 && c2 >= -1e-4 && c3 >= -1e-4
    }

    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    let mut indices: Vec<u32> = (0..n as u32).collect();
    // Ensure positive signed area (clockwise in screen-space Y-down).
    let area2: f32 = (0..n)
        .map(|i| {
            let a = points[i];
            let b = points[(i + 1) % n];
            a.x * b.y - b.x * a.y
        })
        .sum();
    if area2 < 0.0 {
        indices.reverse();
    }

    let mut tris = Vec::with_capacity(n - 2);
    let mut guard = n * n;
    while indices.len() > 3 && guard > 0 {
        guard -= 1;
        let len = indices.len();
        let mut clipped = false;
        for i in 0..len {
            let prev = indices[(i + len - 1) % len];
            let curr = indices[i];
            let next = indices[(i + 1) % len];
            let (a, b, c) = (points[prev as usize], points[curr as usize], points[next as usize]);
            if cross(a, b, c) <= 1e-4 {
                continue;
            }
            let contains_other = indices.iter().copied().any(|idx| {
                idx != prev && idx != curr && idx != next && point_in_triangle(points[idx as usize], a, b, c)
            });
            if !contains_other {
                tris.push([prev, curr, next]);
                indices.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            break;
        }
    }
    if indices.len() == 3 {
        let (a, b, c) = (points[indices[0] as usize], points[indices[1] as usize], points[indices[2] as usize]);
        if cross(a, b, c) > 1e-4 {
            tris.push([indices[0], indices[1], indices[2]]);
        }
    }
    tris
}

fn deformed_rounded_rect_points(rect: Rect, radius: f32, dent: EdgeDent) -> Vec<Pos2> {
    let half = rect.size() * 0.5;
    let r = radius.min(half.x).min(half.y).max(0.0);
    let max_depth = max_dent_for_rect(rect);
    let depth = dent.depth.clamp(0.0, max_depth);
    let mut raw: Vec<(Pos2, Vec2)> = Vec::with_capacity(96);

    let push_arc = |raw: &mut Vec<(Pos2, Vec2)>, corner: Pos2, start: f32, end: f32| {
        const STEPS: usize = 10;
        for step in 0..=STEPS {
            let a = start + (end - start) * (step as f32 / STEPS as f32);
            let n = vec2(a.cos(), a.sin());
            raw.push((corner + n * r, n));
        }
    };
    let push_edge = |raw: &mut Vec<(Pos2, Vec2)>, from: Pos2, to: Pos2, n: Vec2| {
        let len = from.distance(to);
        if len < 2.0 {
            return;
        }
        let segs = (len / 12.0).ceil().max(1.0) as usize;
        for step in 1..segs {
            let frac = step as f32 / segs as f32;
            raw.push((pos2(from.x + (to.x - from.x) * frac, from.y + (to.y - from.y) * frac), n));
        }
    };

    let frac_pi_2 = std::f32::consts::FRAC_PI_2;
    let pi = std::f32::consts::PI;
    let tl = pos2(rect.left() + r, rect.top() + r);
    let tr = pos2(rect.right() - r, rect.top() + r);
    let br = pos2(rect.right() - r, rect.bottom() - r);
    let bl = pos2(rect.left() + r, rect.bottom() - r);

    // Clockwise perimeter: top-left arc -> top edge -> top-right arc -> right edge -> ...
    push_arc(&mut raw, tl, pi, 1.5 * pi);
    push_edge(&mut raw, pos2(tl.x, rect.top()), pos2(tr.x, rect.top()), vec2(0.0, -1.0));
    push_arc(&mut raw, tr, 1.5 * pi, 2.0 * pi);
    push_edge(&mut raw, pos2(rect.right(), tr.y), pos2(rect.right(), br.y), vec2(1.0, 0.0));
    push_arc(&mut raw, br, 0.0, frac_pi_2);
    push_edge(&mut raw, pos2(br.x, rect.bottom()), pos2(bl.x, rect.bottom()), vec2(0.0, 1.0));
    push_arc(&mut raw, bl, frac_pi_2, pi);
    push_edge(&mut raw, pos2(rect.left(), bl.y), pos2(rect.left(), tl.y), vec2(-1.0, 0.0));

    let inv_sigma = 1.0 / AVOID_DENT_SIGMA;
    let dent_n = if dent.normal.length_sq() > 1e-4 {
        dent.normal.normalized()
    } else {
        Vec2::ZERO
    };
    let mut out: Vec<Pos2> = Vec::with_capacity(raw.len());
    for (pt, normal) in raw {
        // Alignment gate prevents denting the opposite edge on thin 48px pills.
        let align = normal.dot(dent_n).max(0.0);
        let d = pt.distance(dent.center) * inv_sigma;
        let weight = (-d * d).exp() * align;
        // Inset by 0.5px so the 1.0px `closed_line` matches `StrokeKind::Inside`
        // with zero 0.5px outward border pop when denting begins.
        let offset = 0.5 + (depth * weight).min(max_depth);
        let shifted = pt - normal * offset;
        let clamped = pos2(
            shifted.x.clamp(rect.left(), rect.right()),
            shifted.y.clamp(rect.top(), rect.bottom()),
        );
        if out.last().map_or(true, |prev| prev.distance_sq(clamped) > 1e-3) {
            out.push(clamped);
        }
    }
    if out.len() > 2 && out.first().unwrap().distance_sq(*out.last().unwrap()) <= 1e-3 {
        out.pop();
    }
    out
}

fn horizontal_span_at_y(points: &[Pos2], y: f32) -> Option<egui::Rangef> {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        if (a.y <= y && b.y >= y) || (b.y <= y && a.y >= y) {
            let dy = b.y - a.y;
            let x = if dy.abs() < 1e-4 {
                a.x
            } else {
                a.x + (b.x - a.x) * ((y - a.y) / dy)
            };
            min_x = min_x.min(x);
            max_x = max_x.max(x);
        }
    }
    (min_x.is_finite() && max_x.is_finite() && max_x > min_x).then_some(egui::Rangef::new(min_x, max_x))
}

fn fitted_height(text: f32, available: f32, previous: f32, header: f32) -> f32 {
    let limit = 520.0_f32.min((available * 0.55).floor().max(1.0));
    (text.ceil() + 62.0 + header)
        .max(90.0)
        .max(previous)
        .min(limit)
}

fn transcript_font() -> FontId {
    FontId::new(16.0, FontFamily::Name("lantern-transcript".into()))
}

fn smooth_voice(energy: f32, recent: &[f32], elapsed: f32) -> f32 {
    let peak = recent
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(0.0_f32, f32::max);
    let target = (peak * 6.0).min(1.0).sqrt();
    let response = if target > energy { 0.055 } else { 0.14 };
    let next = energy + (target - energy) * (1.0 - (-elapsed / response).exp());
    if next < 0.001 {
        0.0
    } else {
        next
    }
}

pub fn work_area_rect(ctx: &egui::Context, _anchor: isize) -> egui::Rect {
    #[cfg(windows)]
    if let Some(rect) = native_work_area(_anchor) {
        let scale = ctx.pixels_per_point().max(0.5);
        return Rect::from_min_max(
            pos2(rect.left as f32 / scale, rect.top as f32 / scale),
            pos2(rect.right as f32 / scale, rect.bottom as f32 / scale),
        );
    }
    Rect::from_min_size(Pos2::ZERO, work_area_size(ctx, _anchor))
}

pub fn work_area_size(ctx: &egui::Context, _anchor: isize) -> egui::Vec2 {
    #[cfg(windows)]
    if let Some(rect) = native_work_area(_anchor) {
        let scale = ctx.pixels_per_point();
        return vec2((rect.right - rect.left) as f32 / scale, (rect.bottom - rect.top) as f32 / scale);
    }
    #[cfg(target_os = "macos")]
    if let Some((w, h)) = crate::macos::work_area_dimensions(_anchor) {
        return vec2(w, h);
    }
    ctx.input(|i| i.viewport().monitor_size)
        .unwrap_or(vec2(1920.0, 1080.0))
}

#[cfg(windows)]
fn native_work_area(anchor: isize) -> Option<windows_sys::Win32::Foundation::RECT> {
    use windows_sys::Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO,
            MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow},
    };
    unsafe {
        let anchor = anchor as HWND;
        let window = if IsWindow(anchor) != 0 { anchor } else { GetForegroundWindow() };
        let monitor = if window.is_null() {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
        } else {
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST)
        };
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        (!monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.rcWork)
    }
}

pub fn animations_enabled() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
        };
        let mut enabled = 0_i32;
        return unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut enabled as *mut i32).cast(),
                0,
            ) != 0
                && enabled != 0
        };
    }
    #[cfg(target_os = "macos")]
    {
        return !crate::macos::reduce_motion_enabled();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    return std::env::var_os("DRAFTR_FORCE_LINES").is_some();
}

#[cfg(windows)]
fn enable_transparent_compositing(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::Graphics::{
        Dwm::{
            DwmEnableBlurBehindWindow, DwmSetWindowAttribute, DWMWCP_DONOTROUND,
            DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE,
            DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
        },
        Gdi::{CreateRectRgn, DeleteObject},
    };
    unsafe {
        // (0, 0, -1, -1) normalizes in GDI to a non-empty 1x1 off-client region
        // (-1, -1, 0, 0), mirroring winit's transparent-window setup so DWM composites
        // the WGL swapchain's 8-bit alpha channel without blur. Do not change this to
        // (0, 0, 0, 0): a NULLREGION breaks DWM per-pixel alpha compositing.
        let region = CreateRectRgn(0, 0, -1, -1);
        if region.is_null() {
            return false;
        }
        let bb = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: 1,
            hRgnBlur: region,
            fTransitionOnMaximized: 0,
        };
        let hr = DwmEnableBlurBehindWindow(hwnd, &bb);
        DeleteObject(region);
        // Suppress Windows 11's automatic 8px corner clip and 1px border on winit's
        // WS_CAPTION window so only the card's 24px rounded shape and shadow show.
        // Unsupported attributes on Windows 10 return an error HRESULT and are ignored.
        let corner_pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            std::ptr::from_ref(&corner_pref).cast(),
            std::mem::size_of_val(&corner_pref) as u32,
        );
        let border_color = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            std::ptr::from_ref(&border_color).cast(),
            std::mem::size_of_val(&border_color) as u32,
        );
        hr >= 0
    }
}

#[cfg(all(windows, test))]
fn protected_window(
    title: &str,
    anchor: isize,
    scale: f32,
) -> Option<windows_sys::Win32::Foundation::HWND> {
    let mut avoid = Avoidance::default();
    protected_window_with_avoidance(title, anchor, scale, &mut avoid, None, false, false, 0.0, false, false)
        .map(|(hwnd, _)| hwnd)
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn protected_window_with_avoidance(
    title: &str,
    anchor: isize,
    scale: f32,
    avoid: &mut Avoidance,
    recording_card: Option<&mut recording_card::RecordingCard>,
    recording: bool,
    recovery: bool,
    t: f64,
    animated: bool,
    pointer_down: bool,
) -> Option<(windows_sys::Win32::Foundation::HWND, bool)> {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::*,
    };

    fn property() -> *const u16 {
        windows_sys::w!("DraftrLanternOriginalWndProc")
    }

    unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_MOUSEACTIVATE {
            return MA_NOACTIVATE as LRESULT;
        }
        if msg == WM_DWMCOMPOSITIONCHANGED {
            let _ = enable_transparent_compositing(hwnd);
        }
        let previous = GetPropW(hwnd, property());
        if previous.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, previous as isize);
            RemovePropW(hwnd, property());
        }
        let previous: WNDPROC = std::mem::transmute(previous);
        CallWindowProcW(previous, hwnd, msg, wp, lp)
    }

    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        let mut owner = 0;
        if hwnd.is_null()
            || GetWindowThreadProcessId(hwnd, &mut owner) != GetCurrentThreadId()
            || owner != std::process::id()
        {
            return None;
        }
        let initialized = GetPropW(hwnd, property()).is_null();
        if initialized {
            let old_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let style = (old_style | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize)
                & !(WS_EX_APPWINDOW as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
            if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) != style {
                return None;
            }
            let previous = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
            if previous == 0 || SetPropW(hwnd, property(), previous as _) == 0 {
                return None;
            }
            if SetWindowLongPtrW(hwnd, GWLP_WNDPROC, window_proc as *const () as isize) == 0 {
                RemovePropW(hwnd, property());
                return None;
            }
            delete_taskbar_tab_best_effort(hwnd);
            let _ = enable_transparent_compositing(hwnd);
        }
        let work = native_work_area(anchor)?;
        let mut card: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut card) == 0 {
            return None;
        }
        // Position in desktop pixels after Windows has sized the card for its display.
        let width = card.right - card.left;
        let height = card.bottom - card.top;
        let scale = scale.max(0.5);
        let work_logical = Rect::from_min_max(
            pos2(work.left as f32 / scale, work.top as f32 / scale),
            pos2(work.right as f32 / scale, work.bottom as f32 / scale),
        );
        let card_logical = vec2(width as f32 / scale, height as f32 / scale);
        let mut pt = POINT { x: 0, y: 0 };
        let cursor_physical = (GetCursorPos(&mut pt) != 0).then_some(pt);
        let cursor_logical = if t > 0.0 {
            cursor_physical.map(|pt| pos2(pt.x as f32 / scale, pt.y as f32 / scale))
        } else {
            None
        };
        let target_logical = if let Some(preview) = recording_card {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
            let primary = if GetSystemMetrics(SM_SWAPBUTTON) == 0 { VK_LBUTTON } else { VK_RBUTTON };
            let primary_down = GetAsyncKeyState(primary as i32) < 0;
            preview.place(work_logical, card_logical, scale, cursor_logical, t, animated, primary_down)
        } else {
            avoid.step_interactive(
                work_logical, card_logical, scale, cursor_logical, recording, recovery,
                t, animated, pointer_down,
            )
        };
        let edge_margin = (8.0 * scale).round() as i32;
        let min_x = if work.right - work.left > width + edge_margin * 2 {
            work.left + edge_margin
        } else {
            work.left
        };
        let max_x = if work.right - work.left > width + edge_margin * 2 {
            (work.right - width - edge_margin).max(min_x)
        } else {
            (work.right - width).max(work.left)
        };
        let min_y = if work.bottom - work.top > height + edge_margin * 2 {
            work.top + edge_margin
        } else {
            work.top
        };
        let max_y = if work.bottom - work.top > height + edge_margin * 2 {
            (work.bottom - height - edge_margin).max(min_y)
        } else {
            (work.bottom - height).max(work.top)
        };
        let x = (target_logical.x * scale).round().clamp(min_x as f32, max_x as f32) as i32;
        let y = (target_logical.y * scale).round().clamp(min_y as f32, max_y as f32) as i32;
        if initialized || IsWindowVisible(hwnd) == 0 || (card.left, card.top) != (x, y) {
            let mut flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW;
            if initialized {
                flags |= SWP_FRAMECHANGED;
            }
            if SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, flags) == 0 {
                return None;
            }
        }
        let hovered = cursor_physical.is_some_and(|p| {
            p.x >= x && p.x < x + width && p.y >= y && p.y < y + height
        });
        Some((hwnd, hovered))
    }
}

#[cfg(windows)]
fn delete_taskbar_tab_best_effort(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows::Win32::Foundation::HWND as WinHwnd;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _com_guard = ComGuard(hr.is_ok());
        // Drop `ITaskbarList` strictly before `ComGuard` runs `CoUninitialize`.
        {
            if let Ok(list) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
                if list.HrInit().is_ok() {
                    let _ = list.DeleteTab(WinHwnd(hwnd));
                }
            }
        }
    }
}

#[cfg(windows)]
mod native_shadow {
    use std::{mem, ptr};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT, SIZE},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    };

    #[derive(Default)]
    pub(super) struct Shadow {
        pub(super) hwnd: HWND,
        layout: Option<(HWND, i32, i32, i32, i32)>,
    }

    impl Shadow {
        /// `bar` is the screen scale and look of a redesign's bar, which has its own size and corners.
        pub(super) fn update(&mut self, card: HWND, bar: Option<(f32, crate::look_style::Look)>) {
            let mut rect: RECT = unsafe { mem::zeroed() };
            if unsafe { GetWindowRect(card, &mut rect) } == 0 {
                return;
            }
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            if !(1..=2048).contains(&width) || !(1..=2048).contains(&height) {
                return;
            }
            let layout = (card, rect.left, rect.top, width, height);
            if self.layout == Some(layout) {
                return;
            }
            let scale = bar.map_or(width as f32 / super::WIDTH, |b| b.0).clamp(0.75, 3.0);
            let padding = (24.0 * scale).ceil() as i32;

            // Fast path: when only position changed (e.g., cursor-avoidance glide), move
            // the existing layered shadow window in O(1) without rebuilding its bitmap.
            if let Some((prev_card, _, _, prev_w, prev_h)) = self.layout {
                if !self.hwnd.is_null() && (prev_card, prev_w, prev_h) == (card, width, height) {
                    let moved = unsafe {
                        SetWindowPos(
                            self.hwnd,
                            card,
                            rect.left - padding,
                            rect.top - padding,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ) != 0
                    };
                    if moved {
                        self.layout = Some(layout);
                        return;
                    }
                    *self = Self::default();
                }
            }

            if self.hwnd.is_null() {
                // A layered transparent sibling cannot consume pointer input from the desktop.
                let style = WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST;
                self.hwnd = unsafe {
                    CreateWindowExW(
                        style,
                        windows_sys::w!("STATIC"),
                        ptr::null(),
                        WS_POPUP,
                        0,
                        0,
                        0,
                        0,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null(),
                    )
                };
                if self.hwnd.is_null() {
                    return;
                }
            }

            // Match `State::draw`'s 1 logical px inset so the shadow meets the card border
            // cleanly with no transparent seam on light desktops.
            let card_w = (width as f32 - 2.0 * scale).max(1.0);
            let card_h = (height as f32 - 2.0 * scale).max(1.0);
            let (corner, cut) = match bar {
                Some((_, crate::look_style::Look::CommandDeck)) => (1.0, super::companion_bar::DECK_CUT),
                Some(_) => (super::companion_bar::LINE_RADIUS, 0.0),
                None => (24.0, 0.0),
            };
            let radius = (corner * scale).min(card_w.min(card_h) / 2.0);
            let origin = POINT {
                x: rect.left - padding,
                y: rect.top - padding,
            };
            let size = SIZE {
                cx: width + padding * 2,
                cy: height + padding * 2,
            };
            let mut pixels = Vec::with_capacity((size.cx * size.cy) as usize);
            for y in 0..size.cy {
                for x in 0..size.cx {
                    let x = (x - padding) as f32 - width as f32 / 2.0;
                    let y = (y - padding) as f32 - height as f32 / 2.0;
                    pixels.push(
                        u32::from(shadow_alpha(
                            x,
                            y,
                            card_w,
                            card_h,
                            radius,
                            cut * scale,
                            scale,
                        )) << 24,
                    );
                }
            }
            let success = unsafe {
                upload(self.hwnd, origin, size, &pixels)
                    && SetWindowPos(
                        self.hwnd,
                        card,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    ) != 0
            };
            if success {
                self.layout = Some(layout);
            } else {
                *self = Self::default();
            }
        }
    }

    impl Drop for Shadow {
        fn drop(&mut self) {
            if !self.hwnd.is_null() {
                unsafe { DestroyWindow(self.hwnd) };
            }
        }
    }

    pub(super) fn shadow_alpha(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        cut: f32,
        scale: f32,
    ) -> u8 {
        let distance = |y: f32| {
            let dx = x.abs() - width / 2.0 + radius;
            let dy = y.abs() - height / 2.0 + radius;
            let round = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            if cut > 0.0 {
                // The top left and bottom right corners are sliced off at 45 degrees.
                round.max(((x + y).abs() - (width + height) / 2.0 + cut) * std::f32::consts::FRAC_1_SQRT_2)
            } else {
                round
            }
        };
        if distance(y) <= 0.0 {
            return 0;
        }
        let d = distance(y - 6.0 * scale) / (11.0 * scale);
        (42.5 * (1.0 - (0.8 * d).tanh())).round() as u8
    }

    unsafe fn upload(hwnd: HWND, origin: POINT, size: SIZE, pixels: &[u32]) -> bool {
        let screen = GetDC(ptr::null_mut());
        if screen.is_null() {
            return false;
        }
        let mem_dc = CreateCompatibleDC(screen);
        let ok = if mem_dc.is_null() {
            false
        } else {
            let mut info: BITMAPINFO = mem::zeroed();
            info.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = size.cx;
            info.bmiHeader.biHeight = -size.cy;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits = ptr::null_mut();
            let bitmap =
                CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            let painted = if bitmap.is_null() || bits.is_null() {
                false
            } else {
                let old = SelectObject(mem_dc, bitmap);
                if old.is_null() || old as isize == -1 {
                    false
                } else {
                    ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    };
                    let src = POINT { x: 0, y: 0 };
                    let uploaded = UpdateLayeredWindow(
                        hwnd, screen, &origin, &size, mem_dc, &src, 0, &blend, ULW_ALPHA,
                    ) != 0;
                    SelectObject(mem_dc, old);
                    uploaded
                }
            };
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            DeleteDC(mem_dc);
            painted
        };
        ReleaseDC(ptr::null_mut(), screen);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recording_card_stays_compact_even_with_live_text() {
        let mut state = State::default();
        let mut card = Card {
            generation: 1,
            recording: true,
            recovery: false,
            show_lab_action: false,
            speaking: false,
            caption: "Recording",
            text: "Live words should stay in the editor",
            status: "Listening",
        };
        state.use_regular_recording_design(&card, true);
        assert!(state.recording_card.is_some());
        assert_eq!(state.recording_card.as_ref().unwrap().size(vec2(800.0, 600.0)), vec2(252.0, 112.0));
        card.status = "Screen Assistant";
        state.use_regular_recording_design(&card, true);
        assert!(state.recording_card.is_some());
        card.recording = false;
        state.use_regular_recording_design(&card, false);
        assert!(state.recording_card.is_none());
    }

    #[test]
    fn cancel_click_is_bound_to_the_recording_at_press() {
        for edge in [false, true] {
            assert_cancel_click_matches_generation(edge);
        }
    }

    fn assert_cancel_click_matches_generation(edge: bool) {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let proportional = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(FontFamily::Name("humanist".into()), proportional.clone());
        fonts.families.insert(FontFamily::Name("lantern-transcript".into()), proportional);
        ctx.set_fonts(fonts);
        let mut state = State::default();
        state.set_recording_card(edge);
        let (width, height, cancel) = if edge {
            (252.0, 112.0, pos2(204.0, 89.0))
        } else {
            (380.0, 144.0, pos2(337.0, 119.0))
        };
        let mut draw = |generation, pressed| {
            let mut cancelled = false;
            let events = match pressed {
                Some(pressed) => vec![egui::Event::PointerButton {
                    pos: cancel,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
                None => Vec::new(),
            };
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, height))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                let card = Card { generation, recording: true, recovery: false, show_lab_action: true, speaking: false, caption: "", text: "", status: "" };
                cancelled = if edge {
                    state.draw_recording_card(ctx, &card, 0.0)
                } else {
                    state.draw(ctx, &card, 0.0, false)
                } == Action::Cancel;
            });
            cancelled
        };
        assert!(!draw(1, None));
        assert!(!draw(1, Some(true)));
        assert!(!draw(2, Some(false)));
        assert!(!draw(2, Some(true)));
        assert!(draw(2, Some(false)));
    }

    #[test]
    fn card_grows_within_work_area_and_voice_reacts_without_noise() {
        assert_eq!(fitted_height(36.0, 1_000.0, 0.0, HEADER), 194.0);
        assert_eq!(fitted_height(12.0, 1_000.0, 194.0, HEADER), 194.0);
        assert_eq!(fitted_height(900.0, 600.0, 0.0, HEADER), 330.0);
        let hot = smooth_voice(0.0, &[0.0, 0.2, f32::NAN], 0.04);
        assert!(hot > 0.4 && hot < 1.0);
        let cooled = smooth_voice(hot, &[0.0; 5], 0.04);
        assert!(cooled > 0.0 && cooled < hot);
        assert_eq!(smooth_voice(0.0, &[f32::NAN, -1.0], 0.04), 0.0);
    }

    #[cfg(windows)]
    #[test]
    fn native_card_moves_into_the_work_area_without_activation() {
        use windows_sys::Win32::{Foundation::{HWND, RECT}, UI::WindowsAndMessaging::*};

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe { DestroyWindow(self.0) };
            }
        }

        let title = format!("Draftr Lantern position test ({})", std::process::id());
        let wide_title: Vec<_> = title.encode_utf16().chain(Some(0)).collect();
        let none = std::ptr::null_mut();
        unsafe {
            let anchor = GetDesktopWindow() as isize;
            let work = native_work_area(anchor).expect("test needs a Windows display");
            let card = TestWindow(CreateWindowExW(
                0, windows_sys::w!("STATIC"), wide_title.as_ptr(), WS_POPUP,
                work.right + 100, work.bottom + 100, 200, 100,
                none, none, none, std::ptr::null(),
            ));
            assert!(!card.0.is_null());
            assert_eq!(IsWindowVisible(card.0), 0);
            assert_eq!(protected_window(&title, anchor, 1.5), Some(card.0));
            let mut bounds: RECT = std::mem::zeroed();
            assert_ne!(GetWindowRect(card.0, &mut bounds), 0);
            // An odd work-area width can leave one extra pixel on either side.
            assert!((bounds.left + bounds.right - work.left - work.right).abs() <= 1);
            assert_eq!(work.bottom - bounds.bottom, 24);
            assert_ne!(IsWindowVisible(card.0), 0);
            assert_ne!(GetForegroundWindow(), card.0);
            assert_eq!(SendMessageW(card.0, WM_MOUSEACTIVATE, 0, 0), MA_NOACTIVATE as isize);
        }
    }

    #[cfg(windows)]
    #[test]
    fn native_card_enables_dwm_transparency_and_disables_system_frame_rounding() {
        use windows_sys::Win32::{
            Foundation::HWND,
            Graphics::Dwm::{
                DwmGetWindowAttribute, DwmIsCompositionEnabled, DwmSetWindowAttribute,
                DWMWCP_DEFAULT, DWMWCP_DONOTROUND, DWMWA_WINDOW_CORNER_PREFERENCE,
            },
            UI::WindowsAndMessaging::*,
        };

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe { DestroyWindow(self.0) };
            }
        }

        assert!(!enable_transparent_compositing(std::ptr::null_mut()));

        let title = format!("Draftr Lantern DWM transparency test ({})", std::process::id());
        let wide_title: Vec<_> = title.encode_utf16().chain(Some(0)).collect();
        let none = std::ptr::null_mut();
        unsafe {
            let anchor = GetDesktopWindow() as isize;
            // Mirror winit's undecorated top-level style (WS_CAPTION | WS_BORDER | WS_SYSMENU).
            let card = TestWindow(CreateWindowExW(
                WS_EX_WINDOWEDGE,
                windows_sys::w!("STATIC"),
                wide_title.as_ptr(),
                WS_CAPTION | WS_BORDER | WS_CLIPSIBLINGS | WS_SYSMENU,
                0,
                0,
                200,
                100,
                none,
                none,
                none,
                std::ptr::null(),
            ));
            assert!(!card.0.is_null());

            let mut before_pref = -1_i32;
            let before_hr = DwmGetWindowAttribute(
                card.0,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                std::ptr::from_mut(&mut before_pref).cast(),
                std::mem::size_of_val(&before_pref) as u32,
            );
            if before_hr >= 0 {
                assert_eq!(before_pref, DWMWCP_DEFAULT);
            }

            assert_eq!(protected_window(&title, anchor, 1.0), Some(card.0));

            if before_hr >= 0 {
                let mut after_pref = -1_i32;
                let after_hr = DwmGetWindowAttribute(
                    card.0,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    std::ptr::from_mut(&mut after_pref).cast(),
                    std::mem::size_of_val(&after_pref) as u32,
                );
                assert!(after_hr >= 0);
                assert_eq!(after_pref, DWMWCP_DONOTROUND);

                // Verify WM_DWMCOMPOSITIONCHANGED in our subclass re-applies DWM attributes.
                let reset_pref = DWMWCP_DEFAULT;
                assert!(
                    DwmSetWindowAttribute(
                        card.0,
                        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                        std::ptr::from_ref(&reset_pref).cast(),
                        std::mem::size_of_val(&reset_pref) as u32,
                    ) >= 0
                );
                SendMessageW(card.0, WM_DWMCOMPOSITIONCHANGED, 0, 0);
                let mut restored_pref = -1_i32;
                assert!(
                    DwmGetWindowAttribute(
                        card.0,
                        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                        std::ptr::from_mut(&mut restored_pref).cast(),
                        std::mem::size_of_val(&restored_pref) as u32,
                    ) >= 0
                );
                assert_eq!(restored_pref, DWMWCP_DONOTROUND);
            }

            let mut dwm_enabled = 0_i32;
            if DwmIsCompositionEnabled(&mut dwm_enabled) >= 0 && dwm_enabled != 0 {
                assert!(enable_transparent_compositing(card.0));
            }
        }
    }

    #[test]
    fn window_title_bumps_only_when_clearing_an_active_card() {
        let mut state = State::default();
        let first = state.window_title();
        state.clear();
        assert_eq!(state.window_title(), first);

        let card1 = Card { generation: 1, recording: true, recovery: false, show_lab_action: true, speaking: false, caption: "", text: "", status: "" };
        state.update(&card1, 0.0, 0.0, false);
        assert_eq!(state.window_title(), first);

        let card2 = Card { generation: 2, recording: true, recovery: false, show_lab_action: true, speaking: false, caption: "", text: "", status: "" };
        state.update(&card2, 0.0, 0.0, false);
        assert_eq!(state.window_title(), first);

        state.clear();
        let second = state.window_title();
        assert_ne!(second, first);
        state.clear();
        assert_eq!(state.window_title(), second);
    }

    #[test]
    fn cursor_in_outer_halo_dents_edge_without_moving_window_and_recovers() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1040.0));
        let card = vec2(WIDTH, 144.0);
        let home = dock_origin(DockSlot::Home, work, card);
        let mut avoid = Avoidance::default();

        // Approach to 24 px above the top edge (inside HALO=44, outside PUSH_DIST=10).
        let halo_cursor = pos2(home.x + card.x * 0.5, home.y - 24.0);
        for step in 0..20 {
            let t = 1.0 + step as f64 * (1.0 / 60.0);
            let pos = avoid.step(work, card, 1.0, Some(halo_cursor), true, t, true, false);
            assert_eq!(avoid.slot, DockSlot::Home);
            assert!((pos.x - home.x).abs() < 0.5 && (pos.y - home.y).abs() < 0.5);
        }
        assert!(avoid.dent_depth > 1.0, "expected visible soft dent, got {}", avoid.dent_depth);
        assert_eq!(avoid.pressure, 0.0);

        // Same-timestamp egui multi-pass call must not spike velocity or break away.
        avoid.step(work, card, 1.0, Some(halo_cursor + vec2(2.0, 0.0)), true, 1.0 + 19.0 / 60.0, true, false);
        assert_eq!(avoid.slot, DockSlot::Home);

        // Pull cursor far away -> dent smoothly relaxes back to 0.
        let far_cursor = pos2(100.0, 100.0);
        for step in 0..40 {
            let t = 2.0 + step as f64 * (1.0 / 60.0);
            avoid.step(work, card, 1.0, Some(far_cursor), true, t, true, false);
        }
        assert_eq!(avoid.dent_depth, 0.0);
        assert!(avoid.active_dent(Rect::from_min_size(Pos2::ZERO, card).shrink(1.0)).is_none());
    }

    #[test]
    fn firm_push_breaks_away_to_clear_dock_and_returns_when_cursor_leaves() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1040.0));
        let card = vec2(WIDTH, 144.0);
        let home = dock_origin(DockSlot::Home, work, card);
        let right = dock_origin(DockSlot::Right, work, card);
        let mut avoid = Avoidance::default();

        // Establish baseline at home, then push firmly from the left edge toward the right.
        avoid.step(work, card, 1.0, Some(pos2(home.x - 60.0, home.y + 72.0)), true, 1.0, true, false);
        let mut t = 1.0;
        let mut broke_away_at = None;
        for step in 1..=25 {
            t += 1.0 / 60.0;
            let cursor = pos2(home.x - 10.0 + step as f32 * 3.0, home.y + 72.0);
            let pos = avoid.step(work, card, 1.0, Some(cursor), true, t, true, false);
            if avoid.slot != DockSlot::Home && broke_away_at.is_none() {
                broke_away_at = Some((step, pos));
                // Smooth glide: does not teleport all the way in a single frame.
                assert!((pos.x - right.x).abs() > 50.0);
                break;
            }
        }
        assert!(broke_away_at.is_some(), "expected horizontal push to trigger breakaway");
        assert_eq!(avoid.slot, DockSlot::Right);

        // While cursor remains in the home zone, Lantern glides to Right and stays there.
        let cursor_in_home = pos2(home.x + 80.0, home.y + 72.0);
        let mut settled = Pos2::ZERO;
        for _ in 0..60 {
            t += 1.0 / 60.0;
            settled = avoid.step(work, card, 1.0, Some(cursor_in_home), true, t, true, false);
        }
        assert_eq!(avoid.slot, DockSlot::Right);
        assert!((settled.x - right.x).abs() < 1.0 && (settled.y - right.y).abs() < 1.0);

        // Move cursor well away from home -> after AVOID_RETURN_DELAY, Lantern glides back home.
        let far = pos2(200.0, 200.0);
        for _ in 0..90 {
            t += 1.0 / 60.0;
            settled = avoid.step(work, card, 1.0, Some(far), true, t, true, false);
        }
        assert_eq!(avoid.slot, DockSlot::Home);
        assert!((settled.x - home.x).abs() < 1.0 && (settled.y - home.y).abs() < 1.0);
    }

    #[test]
    fn top_push_escapes_to_top_center_and_cancel_reachable_from_outside_above_and_right() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1040.0));

        // 1. Calm 300 px/s approach to Cancel from OUTSIDE AVOID_HALO above (both 144px and 260px cards).
        for height in [144.0_f32, 260.0] {
            let card = vec2(WIDTH, height);
            let home = dock_origin(DockSlot::Home, work, card);
            let local_bounds = Rect::from_min_size(Pos2::ZERO, card).shrink(1.0);
            let cancel_center = cancel_button_rect(local_bounds).center();

            let mut calm_top = Avoidance::default();
            let mut t = 1.0;
            let start_y = home.y - AVOID_HALO - 30.0;
            let end_y = home.y + cancel_center.y;
            let steps = ((end_y - start_y) / 5.0).ceil() as usize; // 5 px/frame = 300 px/s at 60fps
            for step in 0..=steps {
                t += 1.0 / 60.0;
                let y = (start_y + step as f32 * 5.0).min(end_y);
                calm_top.step(work, card, 1.0, Some(pos2(home.x + cancel_center.x, y)), true, t, true, false);
                assert_eq!(calm_top.slot, DockSlot::Home, "dodged while approaching Cancel from above (h={height})");
                assert_eq!(calm_top.dent_depth, 0.0, "dented while approaching Cancel from above (h={height})");
            }

            // 2. Calm 300 px/s approach to Cancel from OUTSIDE AVOID_HALO on the right.
            let mut calm_right = Avoidance::default();
            let mut t = 1.0;
            let start_x = home.x + card.x + AVOID_HALO + 30.0;
            let end_x = home.x + cancel_center.x;
            let steps = ((start_x - end_x) / 5.0).ceil() as usize;
            for step in 0..=steps {
                t += 1.0 / 60.0;
                let x = (start_x - step as f32 * 5.0).max(end_x);
                calm_right.step(work, card, 1.0, Some(pos2(x, home.y + cancel_center.y)), true, t, true, false);
                assert_eq!(calm_right.slot, DockSlot::Home, "dodged while approaching Cancel from right (h={height})");
                assert_eq!(calm_right.dent_depth, 0.0, "dented while approaching Cancel from right (h={height})");
            }
        }

        // 3. Pushing into the top-center edge (away from Cancel) escapes vertically to TopCenter.
        let card = vec2(WIDTH, 144.0);
        let home = dock_origin(DockSlot::Home, work, card);
        let mut top_push = Avoidance::default();
        let mut t = 1.0;
        top_push.step(work, card, 1.0, Some(pos2(home.x + 160.0, home.y - 30.0)), true, t, true, false);
        for step in 1..=25 {
            t += 1.0 / 60.0;
            let cursor = pos2(home.x + 160.0, home.y - 6.0 + step as f32 * 2.5);
            top_push.step(work, card, 1.0, Some(cursor), true, t, true, false);
            if top_push.slot != DockSlot::Home {
                break;
            }
        }
        assert_eq!(top_push.slot, DockSlot::TopCenter);
    }

    #[test]
    fn returning_home_past_stationary_bystander_never_ping_pongs() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1040.0));
        let card = vec2(WIDTH, 300.0);
        let home = dock_origin(DockSlot::Home, work, card);
        let mut avoid = Avoidance::default();
        avoid.slot = DockSlot::TopCenter;
        avoid.pos = Some(dock_origin(DockSlot::TopCenter, work, card));

        // Stationary cursor resting just above home_zone along the vertical return path.
        let bystander = pos2(home.x + card.x * 0.5, home.y - AVOID_RETURN_MARGIN - 12.0);
        let mut t = 1.0;
        let mut settled = Pos2::ZERO;
        for _ in 0..180 {
            t += 1.0 / 60.0;
            settled = avoid.step(work, card, 1.0, Some(bystander), true, t, true, false);
        }
        assert_eq!(avoid.slot, DockSlot::Home, "card ping-ponged off stationary bystander");
        assert!((settled.y - home.y).abs() < 1.0);

        // Also verify cursor == None while off-Home still returns Home cleanly.
        avoid.slot = DockSlot::Right;
        avoid.pos = Some(dock_origin(DockSlot::Right, work, card));
        for _ in 0..120 {
            t += 1.0 / 60.0;
            avoid.step(work, card, 1.0, None, true, t, true, false);
        }
        assert_eq!(avoid.slot, DockSlot::Home);
    }

    #[test]
    fn scale_change_and_card_resize_keep_card_anchored_without_jumps() {
        let work_1x = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1040.0));
        let card_tall = vec2(WIDTH, 300.0);
        let card_pill = vec2(WIDTH, 48.0);
        let mut avoid = Avoidance::default();

        // Start settled at Home on a 300px tall live-transcript card.
        let pos0 = avoid.step(work_1x, card_tall, 1.0, Some(pos2(100.0, 100.0)), true, 1.0, true, false);
        assert_eq!(pos0, dock_origin(DockSlot::Home, work_1x, card_tall));

        // Recording stops -> shrinks to 48px Working pill: stays bottom-anchored, no 252px air drop.
        let pos_pill = avoid.step(work_1x, card_pill, 1.0, Some(pos2(100.0, 100.0)), false, 1.016, true, false);
        let expected_pill = dock_origin(DockSlot::Home, work_1x, card_pill);
        assert!((pos_pill.y - expected_pill.y).abs() < 1.0, "pill dropped from mid-air: got {}, expected {}", pos_pill.y, expected_pill.y);

        // Mid-session DPI/zoom change (1.0 -> 2.0): work & cursor rescale, no velocity spike or dodge.
        let work_2x = Rect::from_min_size(Pos2::ZERO, vec2(960.0, 520.0));
        let pos_2x = avoid.step(work_2x, card_pill, 2.0, Some(pos2(50.0, 50.0)), false, 1.032, true, false);
        assert_eq!(avoid.slot, DockSlot::Home);
        assert_eq!(avoid.vel, Vec2::ZERO);
        assert!(pos_2x.x >= work_2x.left() && pos_2x.x <= work_2x.right() - card_pill.x);
    }

    #[test]
    fn reduced_motion_skips_dent_and_snaps_cleanly() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1040.0));
        let card = vec2(WIDTH, 144.0);
        let home = dock_origin(DockSlot::Home, work, card);
        let top = dock_origin(DockSlot::TopCenter, work, card);
        let mut avoid = Avoidance::default();

        let mut t = 1.0;
        avoid.step(work, card, 1.0, Some(pos2(home.x + 190.0, home.y - 30.0)), false, t, false, false);
        let mut final_pos = home;
        for step in 1..=30 {
            t += 1.0 / 60.0;
            let cursor = pos2(home.x + 190.0, home.y - 4.0 + step as f32 * 2.5);
            final_pos = avoid.step(work, card, 1.0, Some(cursor), false, t, false, false);
            assert_eq!(avoid.dent_depth, 0.0);
            if avoid.slot != DockSlot::Home {
                break;
            }
        }
        assert_eq!(avoid.slot, DockSlot::TopCenter);
        assert_eq!(final_pos, top);
    }

    #[test]
    fn deformed_contour_has_no_opposite_bleed_or_folded_triangles() {
        fn tri_cross(a: Pos2, b: Pos2, c: Pos2) -> f32 {
            (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
        }

        for height in [48.0_f32, 90.0, 144.0, 520.0] {
            let rect = Rect::from_min_size(pos2(1.0, 1.0), vec2(WIDTH - 2.0, height - 2.0));
            let cases = [
                ("left", pos2(rect.left(), rect.center().y), vec2(-1.0, 0.0)),
                ("top_center", pos2(rect.center().x, rect.top()), vec2(0.0, -1.0)),
                ("top_offcenter", pos2(rect.left() + 60.0, rect.top()), vec2(0.0, -1.0)),
                ("bottom_offcenter", pos2(rect.right() - 60.0, rect.bottom()), vec2(0.0, 1.0)),
                ("corner", pos2(rect.left() + 6.0, rect.top() + 6.0), vec2(-0.707, -0.707)),
            ];
            for (name, center, normal) in cases {
                let dent = EdgeDent { center, normal, depth: AVOID_MAX_DENT };
                let pts = deformed_rounded_rect_points(rect, CARD_RADIUS, dent);
                assert!(pts.len() >= 48);
                // No duplicate consecutive vertices.
                for i in 0..pts.len() {
                    let next = pts[(i + 1) % pts.len()];
                    assert!(
                        pts[i].distance_sq(next) > 1e-3,
                        "duplicate vertex on h={height} case={name}"
                    );
                }
                // All points stay inside rect; top dent must not bleed onto bottom edge.
                for &p in &pts {
                    assert!(p.x >= rect.left() - 1e-3 && p.x <= rect.right() + 1e-3);
                    assert!(p.y >= rect.top() - 1e-3 && p.y <= rect.bottom() + 1e-3);
                }
                if name == "top_center" || name == "top_offcenter" {
                    let max_y = pts.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
                    // Bottom edge sits at rect.bottom() - 0.5 (the 0.5px Inside stroke inset),
                    // with zero inward dent bleed from the top edge.
                    assert!(
                        (max_y - (rect.bottom() - 0.5)).abs() < 0.05,
                        "top dent bled onto bottom edge on h={height} ({name}): max_y={max_y}, expected {}",
                        rect.bottom() - 0.5
                    );
                }
                // Ear-clipped triangles must all have strictly positive signed area (zero folds).
                let tris = triangulate_simple_polygon(&pts);
                assert_eq!(tris.len(), pts.len() - 2, "incomplete triangulation on h={height} ({name})");
                for [a, b, c] in tris {
                    let area2 = tri_cross(pts[a as usize], pts[b as usize], pts[c as usize]);
                    assert!(area2 > 0.0, "folded triangle ({area2}) on h={height} ({name})");
                }
            }

            // Left-edge dent clips the horizontal divider span cleanly.
            let left_dent = EdgeDent {
                center: pos2(rect.left(), rect.center().y),
                normal: vec2(-1.0, 0.0),
                depth: AVOID_MAX_DENT,
            };
            let pts = deformed_rounded_rect_points(rect, CARD_RADIUS, left_dent);
            let span = horizontal_span_at_y(&pts, rect.center().y).expect("horizontal span");
            assert!(span.min > rect.left() + 8.0);
            assert!((span.max - (rect.right() - 0.5)).abs() < 1.0);
        }
    }

    #[cfg(windows)]
    #[test]
    fn shadow_fast_path_moves_without_recreating_hwnd_and_tracks_card() {
        use windows_sys::Win32::{Foundation::{HWND, RECT}, UI::WindowsAndMessaging::*};

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe { DestroyWindow(self.0) };
            }
        }

        let none = std::ptr::null_mut();
        unsafe {
            let card = TestWindow(CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                windows_sys::w!("Draftr Lantern Shadow Move Test"),
                WS_POPUP | WS_VISIBLE,
                100,
                100,
                380,
                144,
                none,
                none,
                none,
                std::ptr::null(),
            ));
            assert!(!card.0.is_null());

            let mut shadow = native_shadow::Shadow::default();
            shadow.update(card.0, None);
            let first_hwnd = shadow.hwnd;
            assert!(!first_hwnd.is_null());

            // Move card without resizing -> O(1) SetWindowPos fast path reuses shadow HWND.
            assert_ne!(
                SetWindowPos(card.0, HWND_TOPMOST, 220, 180, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE),
                0
            );
            shadow.update(card.0, None);
            assert_eq!(shadow.hwnd, first_hwnd);

            let mut card_rect: RECT = std::mem::zeroed();
            let mut shadow_rect: RECT = std::mem::zeroed();
            assert_ne!(GetWindowRect(card.0, &mut card_rect), 0);
            assert_ne!(GetWindowRect(shadow.hwnd, &mut shadow_rect), 0);
            // Shadow is padded symmetrically by 24px around the 380x144 card at 1x scale.
            assert_eq!(shadow_rect.left, card_rect.left - 24);
            assert_eq!(shadow_rect.top, card_rect.top - 24);
            assert_eq!(shadow_rect.right - shadow_rect.left, 380 + 48);
            assert_eq!(shadow_rect.bottom - shadow_rect.top, 144 + 48);
        }
    }

    #[cfg(windows)]
    #[test]
    fn shadow_is_empty_inside_the_card_and_feathers_outside() {
            let alpha = |y| native_shadow::shadow_alpha(0.0, y, 380.0, 200.0, 24.0, 0.0, 1.0);
        assert_eq!(alpha(50.0), 0);
        assert!(alpha(101.0) > alpha(112.0));
        assert!(alpha(112.0) > alpha(123.0));
        assert!(alpha(102.0) > alpha(-102.0));
    }

    #[test]
    fn recovery_card_stays_settled_and_emits_copy_send_and_dismiss_actions() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1040.0));
        let card = vec2(WIDTH, 144.0);
        let home = dock_origin(DockSlot::Home, work, card);
        let mut avoid = Avoidance::default();

        // Pushing directly onto a recovery card must NOT dodge or dent.
        let mut t = 1.0;
        for step in 1..=25 {
            t += 1.0 / 60.0;
            let cursor = pos2(home.x + step as f32 * 4.0, home.y + 72.0);
            avoid.step_interactive(work, card, 1.0, Some(cursor), false, true, t, true, false);
            assert_eq!(avoid.slot, DockSlot::Home);
        }

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let proportional = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(FontFamily::Name("humanist".into()), proportional.clone());
        fonts.families.insert(FontFamily::Name("lantern-transcript".into()), proportional);
        ctx.set_fonts(fonts);
        let state = State::default();
        let (w, h) = (380.0, 160.0);
        let recovery_card = Card {
            generation: 5,
            recording: false,
            recovery: true,
            show_lab_action: true,
            speaking: false,
            caption: "Ready",
            text: "Recovered dictation text",
            status: "Open Draftr to recover text",
        };
        let click_at = |x: f32, y: f32| {
            let mut out = Action::None;
            for events in [
                vec![egui::Event::PointerMoved(pos2(x, y))],
                vec![
                    egui::Event::PointerMoved(pos2(x, y)),
                    egui::Event::PointerButton {
                        pos: pos2(x, y),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![
                    egui::Event::PointerMoved(pos2(x, y)),
                    egui::Event::PointerButton {
                        pos: pos2(x, y),
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    out = state.draw(ctx, &recovery_card, 0.0, false);
                });
            }
            out
        };
        let footer_y = h - 1.0 - 24.0;
        let r = w - 1.0;
        assert_eq!(click_at(r - 36.0 - 62.0 - 58.0 + 27.0, footer_y), Action::Copy);
        assert_eq!(click_at(r - 36.0 - 62.0 + 29.0, footer_y), Action::SendToLab);
        assert_eq!(click_at(r - 36.0 + 13.0, footer_y), Action::Dismiss);
    }

    #[test]
    fn recovery_stack_caps_at_three_items_newest_first_and_supports_remove() {
        let mut stack = RecoveryStack::new();
        assert!(stack.is_empty());
        for id in 1..=5 {
            stack.push(RecoveryItem {
                id,
                label: format!("Item {id}"),
                text: format!("Recovered text {id}"),
            });
        }
        assert_eq!(stack.len(), MAX_RECOVERY_STACK);
        assert_eq!(
            stack.items().iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![5, 4, 3]
        );
        // Re-pushing an existing ID moves it to the top without duplicating.
        stack.push(RecoveryItem {
            id: 3,
            label: "Item 3 updated".into(),
            text: "Updated".into(),
        });
        assert_eq!(
            stack.items().iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![3, 5, 4]
        );
        let removed = stack.remove(5).expect("id 5 should be removed");
        assert_eq!(removed.id, 5);
        assert_eq!(
            stack.items().iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![3, 4]
        );
        stack.clear();
        assert!(stack.is_empty());
    }

    fn recovery_frame(
        ctx: &egui::Context,
        card: &RecoveryCard<'_>,
        events: Vec<egui::Event>,
    ) -> (RecoveryAction, Vec<(String, Pos2)>) {
        let mut state = State::default();
        let size = state.size_recovery_stack(ctx, vec2(1920.0, 1040.0), card.items);
        assert_eq!(size.x, WIDTH);
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut action = RecoveryAction::None;
        let full = ctx.run(egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        }, |ctx| action = state.draw_recovery_stack(ctx, card, false));
        let labels = full.shapes.iter().filter_map(|clipped| {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                let center = t.pos + t.galley.size() * 0.5;
                if clipped.clip_rect.contains(center) && screen.contains(center) {
                    return Some((t.galley.text().to_owned(), center));
                }
            }
            None
        }).collect();
        (action, labels)
    }

    fn recovery_click(ctx: &egui::Context, card: &RecoveryCard<'_>, label: &str) -> RecoveryAction {
        let (_, labels) = recovery_frame(ctx, card, vec![]);
        let pos = labels.iter().find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("Missing {label}: {labels:?}")).1;
        recovery_frame(ctx, card, vec![egui::Event::PointerMoved(pos)]);
        let click = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        recovery_frame(ctx, card, vec![click(true)]);
        recovery_frame(ctx, card, vec![click(false)]).0
    }

    fn recovery_context() -> egui::Context {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let proportional = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(FontFamily::Name("humanist".into()), proportional.clone());
        fonts.families.insert(FontFamily::Name("lantern-transcript".into()), proportional);
        ctx.set_fonts(fonts);
        ctx
    }

    #[test]
    fn stacked_recovery_hides_other_words_and_checks_scope() {
        let ctx = recovery_context();
        let items = [10, 20, 30, 40].map(|id| RecoveryItem {
            id, label: format!("Item {id}"), text: format!("private {id}"),
        });
        let mut card = RecoveryCard {
            generation: 9, items: &items, show_lab_action: true,
            total: 7, expanded: Some(20), more: None, pending: false, copied: None,
        };
        let (_, labels) = recovery_frame(&ctx, &card, vec![]);
        let has = |s: &str| labels.iter().any(|(t, _)| t.contains(s));
        assert!(has("3 of 7 shown") && has("Review on Home") && has("private 20"));
        assert!(!has("Clear all") && !has("private 10") && !has("private 30") && !has("Item 40"));
        assert_eq!(labels.iter().filter(|(s, _)| s == "Reveal").count(), 2);
        for id in [None, Some(40)] {
            card.expanded = id;
            let (_, labels) = recovery_frame(&ctx, &card, vec![]);
            assert!(!labels.iter().any(|(t, _)| t.contains("private") || t == "Copy"));
        }
    }

    #[test]
    fn stacked_recovery_ignores_a_release_after_the_item_or_operation_changes() {
        let ctx = recovery_context();
        let first = [RecoveryItem { id: 10, label: "Kept".into(), text: "First".into() }];
        let next = [RecoveryItem { id: 20, label: "Kept".into(), text: "Next".into() }];
        let mut card = RecoveryCard {
            generation: 9, items: &first, show_lab_action: true,
            total: 1, expanded: Some(10), more: None, pending: false, copied: None,
        };
        let (_, labels) = recovery_frame(&ctx, &card, vec![]);
        let pos = labels.iter().find(|(t, _)| t == "Copy").unwrap().1;
        let pointer = |pressed| vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        }];
        recovery_frame(&ctx, &card, vec![egui::Event::PointerMoved(pos)]);
        recovery_frame(&ctx, &card, pointer(true));
        card.items = &next;
        card.expanded = Some(20);
        assert_eq!(recovery_frame(&ctx, &card, pointer(false)).0, RecoveryAction::None);
        recovery_frame(&ctx, &card, pointer(true));
        card.pending = true;
        assert_eq!(recovery_frame(&ctx, &card, pointer(false)).0, RecoveryAction::None);
        assert_eq!(recovery_click(&ctx, &card, "Resolve clipboard"), RecoveryAction::ResolveClipboard);
    }

    #[test]
    fn stacked_recovery_card_renders_up_to_three_items_and_emits_per_item_actions() {
        let ctx = recovery_context();
        let items = [10, 20, 30, 40].map(|id| RecoveryItem {
            id, label: format!("Item {id}"), text: format!("private {id}"),
        });
        let mut card = RecoveryCard {
            generation: 9, items: &items, show_lab_action: true,
            total: 4, expanded: Some(10), more: None, pending: false, copied: None,
        };
        assert_eq!(recovery_click(&ctx, &card, "Review on Home"), RecoveryAction::Review);
        assert_eq!(recovery_click(&ctx, &card, "Hide"), RecoveryAction::Hide);
        assert_eq!(recovery_click(&ctx, &card, "Copy"), RecoveryAction::Copy(10));
        card.copied = Some(10);
        let (_, labels) = recovery_frame(&ctx, &card, vec![]);
        assert!(labels.iter().any(|(s, _)| s == "Copied · still kept"));
        assert_eq!(recovery_click(&ctx, &card, "Reveal"), RecoveryAction::Reveal(20));
        card.expanded = Some(20);
        let (_, labels) = recovery_frame(&ctx, &card, vec![]);
        assert!(!labels.iter().any(|(s, _)| s == "Copied · still kept"));
        assert_eq!(recovery_click(&ctx, &card, "More"), RecoveryAction::More(20));
        card.more = Some(20);
        assert_eq!(recovery_click(&ctx, &card, "Move to Writing"), RecoveryAction::SendToLab(20));
        assert_eq!(recovery_click(&ctx, &card, "Remove…"), RecoveryAction::Dismiss(20));
        card.expanded = Some(30);
        card.pending = true;
        assert_eq!(recovery_click(&ctx, &card, "Resolve clipboard"), RecoveryAction::ResolveClipboard);
        let (_, labels) = recovery_frame(&ctx, &card, vec![]);
        assert!(!labels.iter().any(|(s, _)| s == "Copy" || s == "Remove…"));
    }

    #[cfg(windows)]
    #[test]
    fn capture_exclusion_respects_demo_mode_and_preserves_dwm_and_noactivate() {
        use windows_sys::Win32::{
            Foundation::HWND,
            Graphics::Dwm::{
                DwmGetWindowAttribute, DWMWCP_DONOTROUND, DWMWA_WINDOW_CORNER_PREFERENCE,
            },
            UI::WindowsAndMessaging::*,
        };

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe { DestroyWindow(self.0) };
            }
        }

        let mut state = State::default();
        assert!(!state.effective_exclude_from_capture());
        state.set_exclude_from_capture(true);
        assert!(state.effective_exclude_from_capture());
        state.set_demo_mode(true);
        assert!(!state.effective_exclude_from_capture());
        // Settings survive `clear()`.
        state.clear();
        assert!(!state.effective_exclude_from_capture());
        state.set_demo_mode(false);
        assert!(state.effective_exclude_from_capture());

        let title = state.window_title();
        let wide_title: Vec<_> = title.encode_utf16().chain(Some(0)).collect();
        let none = std::ptr::null_mut();
        unsafe {
            let anchor = GetDesktopWindow() as isize;
            let card = TestWindow(CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                wide_title.as_ptr(),
                WS_POPUP,
                -30_000,
                -30_000,
                380,
                144,
                none,
                none,
                none,
                std::ptr::null(),
            ));
            assert!(!card.0.is_null());

            // 1. Demo mode bypasses WDA_EXCLUDEFROMCAPTURE even when exclude_from_capture is true.
            state.set_demo_mode(true);
            assert!(state.show_without_focus(&title, anchor, 1.0, false, true, 0.0, false, false));
            let mut affinity = 0u32;
            if GetWindowDisplayAffinity(card.0, &mut affinity) != 0 {
                assert_eq!(affinity, WDA_NONE);
            }

            // 2. Normal mode applies WDA_EXCLUDEFROMCAPTURE while preserving WS_EX_NOACTIVATE & DWM.
            state.set_demo_mode(false);
            assert!(state.show_without_focus(&title, anchor, 1.0, false, true, 0.0, false, false));
            if GetWindowDisplayAffinity(card.0, &mut affinity) != 0 {
                // On Win10 2004+/Win11 this equals WDA_EXCLUDEFROMCAPTURE; older builds stay WDA_NONE.
                assert!(affinity == WDA_EXCLUDEFROMCAPTURE || affinity == WDA_NONE);
            }
            assert_ne!(GetWindowLongPtrW(card.0, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE, 0);
            assert_eq!(SendMessageW(card.0, WM_MOUSEACTIVATE, 0, 0), MA_NOACTIVATE as isize);

            let mut pref = -1_i32;
            if DwmGetWindowAttribute(
                card.0,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                std::ptr::from_mut(&mut pref).cast(),
                std::mem::size_of_val(&pref) as u32,
            ) >= 0
            {
                assert_eq!(pref, DWMWCP_DONOTROUND);
            }

            // 3. Toggling off alongside a generation bump (reused HWND via State::update)
            //    must still reset WDA_NONE rather than leaving WDA_EXCLUDEFROMCAPTURE stuck.
            let gen1 = Card {
                generation: 1,
                recording: false,
                recovery: true,
                show_lab_action: true,
                speaking: false,
                caption: "",
                text: "First",
                status: "",
            };
            state.update(&gen1, 0.0, 0.0, false);
            assert!(state.show_without_focus(&title, anchor, 1.0, false, true, 0.0, false, false));

            state.set_exclude_from_capture(false);
            let gen2 = Card {
                generation: 2,
                recording: false,
                recovery: true,
                show_lab_action: true,
                speaking: false,
                caption: "",
                text: "Second",
                status: "",
            };
            state.update(&gen2, 0.0, 0.0, false);
            assert!(state.show_without_focus(&title, anchor, 1.0, false, true, 0.0, false, false));
            if GetWindowDisplayAffinity(card.0, &mut affinity) != 0 {
                assert_eq!(affinity, WDA_NONE);
            }
        }
    }

    #[test]
    fn recovery_cards_omit_to_lab_and_shift_copy_when_show_lab_action_is_false() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let proportional = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(FontFamily::Name("humanist".into()), proportional.clone());
        fonts.families.insert(FontFamily::Name("lantern-transcript".into()), proportional);
        ctx.set_fonts(fonts);

        let state = State::default();
        let (w, h) = (380.0, 160.0);
        let recovery_card = Card {
            generation: 11,
            recording: false,
            recovery: true,
            show_lab_action: false,
            speaking: false,
            caption: "Ready",
            text: "Recovered dictation text",
            status: "Open Draftr to recover text",
        };

        let mut saw_to_lab = false;
        let click_at = |x: f32, y: f32, saw_to_lab: &mut bool| {
            let mut out = Action::None;
            for events in [
                vec![egui::Event::PointerMoved(pos2(x, y))],
                vec![
                    egui::Event::PointerMoved(pos2(x, y)),
                    egui::Event::PointerButton {
                        pos: pos2(x, y),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![
                    egui::Event::PointerMoved(pos2(x, y)),
                    egui::Event::PointerButton {
                        pos: pos2(x, y),
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    events,
                    ..Default::default()
                };
                let full = ctx.run(input, |ctx| {
                    out = state.draw(ctx, &recovery_card, 0.0, false);
                });
                for clipped in &full.shapes {
                    if let egui::epaint::Shape::Text(t) = &clipped.shape {
                        if t.galley.text().contains("to Lab") {
                            *saw_to_lab = true;
                        }
                    }
                }
            }
            out
        };

        let footer_y = h - 1.0 - 24.0;
        let r = w - 1.0;
        // Shifted Copy sits directly left of Dismiss (no "to Lab" gap).
        assert_eq!(click_at(r - 36.0 - 58.0 + 27.0, footer_y, &mut saw_to_lab), Action::Copy);
        // Where Copy used to sit when "to Lab" was present must do nothing (never SendToLab).
        assert_eq!(click_at(r - 36.0 - 62.0 - 58.0 + 27.0, footer_y, &mut saw_to_lab), Action::None);
        assert_eq!(click_at(r - 36.0 + 13.0, footer_y, &mut saw_to_lab), Action::Dismiss);
        assert!(!saw_to_lab, "draw must omit 'to Lab' when show_lab_action is false");

        // Writing stays unavailable even with the secondary actions open.
        let items = [RecoveryItem { id: 10, label: "Slack".into(), text: "First missed message".into() }];
        let mut stack = RecoveryCard {
            generation: 12, items: &items, show_lab_action: false,
            total: 1, expanded: Some(10), more: None, pending: false, copied: None,
        };
        assert_eq!(recovery_click(&ctx, &stack, "Copy"), RecoveryAction::Copy(10));
        stack.more = Some(10);
        let (_, labels) = recovery_frame(&ctx, &stack, vec![]);
        assert!(!labels.iter().any(|(s, _)| s.contains("Writing") || s.contains("Lab")));
        assert_eq!(recovery_click(&ctx, &stack, "Remove…"), RecoveryAction::Dismiss(10));
    }

    #[test]
    fn high_contrast_lantern_palette_meets_wcag_aa_contrast() {
        fn luminance(c: Color32) -> f64 {
            fn lin(v: u8) -> f64 {
                let s = v as f64 / 255.0;
                if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
            }
            0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
        }
        fn contrast(a: Color32, b: Color32) -> f64 {
            let (l1, l2) = (luminance(a), luminance(b));
            (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
        }

        let pal = LanternPalette::new(true);
        assert!(contrast(pal.text, pal.bg) >= 7.0);
        assert!(contrast(pal.muted, pal.bg) >= 7.0);
        assert!(contrast(pal.accent, pal.bg) >= 7.0);
        assert!(contrast(pal.bg, pal.accent) >= 7.0);
        assert!(contrast(pal.text, pal.chip_bg) >= 7.0);
        let voice = pal.voice_palette(None, true);
        assert!(contrast(voice.secondary, voice.tile_bg) >= 7.0);
        assert!(contrast(voice.accent, voice.well_bg) >= 7.0);
    }

    #[test]
    fn stacked_recovery_labels_and_controls_are_legible_across_themes() {
        use crate::theme::{contrast_ratio, ThemeId};
        for theme in ThemeId::ALL {
            let p = theme.palette();
            let pal = LanternPalette::resolve(Some(p), false);
            for (fg, bg) in [
                (pal.recovery_label(Some(p), false), pal.bg),
                (pal.text, pal.bg), (pal.muted, pal.bg),
                (pal.text, pal.chip_bg), (pal.accent_fg, pal.accent),
            ] {
                assert!(contrast_ratio(fg, bg) >= 4.5, "{}", theme.label());
            }
        }
    }

    #[test]
    fn textured_themes_lantern_palette_meets_wcag_aa() {
        use crate::theme::contrast_ratio;
        for theme in crate::theme::ThemeId::ALL.into_iter().filter(|t| t.is_textured()) {
            let tp = theme.palette();
            let pal = LanternPalette::resolve(Some(tp), false);
            let name = theme.label();
            assert!(contrast_ratio(pal.text, pal.bg) >= 7.0, "{name}: lantern text vs bg");
            assert!(contrast_ratio(pal.muted, pal.bg) >= 4.5, "{name}: lantern muted vs bg");
            assert!(contrast_ratio(pal.accent, pal.bg) >= 4.5, "{name}: lantern accent vs bg");
            assert!(contrast_ratio(pal.accent_fg, pal.accent) >= 7.0, "{name}: lantern copy btn accent_fg vs accent");
            assert!(contrast_ratio(pal.text, pal.chip_bg) >= 4.5, "{name}: lantern text vs chip_bg");
            assert!(contrast_ratio(pal.border, pal.bg) >= 3.0, "{name}: lantern border vs bg");
            let voice = pal.voice_palette(Some(tp), false);
            assert!(contrast_ratio(voice.secondary, voice.tile_bg) >= 7.0, "{name}: lantern voice secondary");
            assert!(contrast_ratio(voice.accent, voice.well_bg) >= 4.5, "{name}: lantern voice accent");

            // High Contrast always overrides any textured theme palette with AAA contrast.
            let hc = LanternPalette::resolve(Some(tp), true);
            assert_eq!(hc.bg, LanternPalette::new(true).bg);
            assert!(contrast_ratio(hc.text, hc.bg) >= 7.0);
            assert!(contrast_ratio(hc.accent_fg, hc.accent) >= 7.0);
        }

        // State::clear() and State::update() generation transitions preserve theme_palette.
        let mut st = State::default();
        let tp = crate::theme::ThemeId::AtelierObsidian.palette();
        st.set_theme_palette(Some(tp));
        let card = Card {
            generation: 1,
            recording: true,
            recovery: false,
            show_lab_action: false,
            speaking: false,
            caption: "Live preview",
            text: "Hello",
            status: "Listening",
        };
        st.update(&card, 0.1, 0.2, true);
        assert_eq!(st.theme_palette.map(|p| p.accent), Some(tp.accent));
        st.clear();
        assert_eq!(st.theme_palette.map(|p| p.accent), Some(tp.accent));
    }

    #[test]
    fn screen_assistant_reply_has_separate_stop_and_settings_buttons() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let proportional = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(FontFamily::Name("humanist".into()), proportional.clone());
        fonts.families.insert(FontFamily::Name("lantern-transcript".into()), proportional);
        ctx.set_fonts(fonts);

        let state = State::default();
        let (w, h) = (380.0, 160.0);
        let card = Card {
            generation: 21,
            recording: false,
            recovery: true,
            show_lab_action: true,
            speaking: true,
            caption: "Screen Assistant",
            text: "The button says Save changes.",
            status: "Screen Assistant",
        };
        let footer_y = h - 1.0 - 24.0;
        let r = w - 1.0;
        let stop_center_x = r - 36.0 - 62.0 - 58.0 - 56.0 + 26.0;

        for (x, expected) in [(stop_center_x, Action::StopSpeech), (25.0, Action::AssistantSettings)] {
            let mut out = Action::None;
            for events in [
                vec![egui::Event::PointerMoved(pos2(x, footer_y))],
                vec![
                    egui::Event::PointerMoved(pos2(x, footer_y)),
                    egui::Event::PointerButton {
                        pos: pos2(x, footer_y),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![
                    egui::Event::PointerMoved(pos2(x, footer_y)),
                    egui::Event::PointerButton {
                        pos: pos2(x, footer_y),
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    out = state.draw(ctx, &card, 0.0, false);
                });
            }
            assert_eq!(out, expected);
        }
    }

    #[test]
    fn demo_recording_card_renders_listening_finish_and_discard() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let proportional = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(FontFamily::Name("humanist".into()), proportional.clone());
        fonts.families.insert(FontFamily::Name("lantern-transcript".into()), proportional);
        ctx.set_fonts(fonts);

        let mut state = State::default();
        let card = Card {
            generation: 1,
            recording: true,
            recovery: false,
            show_lab_action: true,
            speaking: false,
            caption: "Release hotkey to finish",
            text: "",
            status: "Listening",
        };
        state.set_demo_mode(true);
        state.set_theme_palette(Some(crate::theme::ThemeId::AtelierObsidian.palette()));
        state.update(&card, 0.5, 0.092, true);
        state.use_regular_recording_design(&card, false);

        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(RECORDING_CARD_WIDTH + 64.0, RECORDING_CARD_HEIGHT + 64.0),
            )),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            let _ = state.draw_recording_card_demo(ctx, &card, 0.5);
        });
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        for expected in ["Listening", "Release to finish", "Finish", "Discard"] {
            assert!(
                texts.iter().any(|t| t == expected),
                "expected '{expected}' in demo Lantern shapes, got {texts:?}"
            );
        }
        assert!(
            !texts.iter().any(|t| t.contains("v1.12")),
            "demo Lantern must not render legacy v1.12 text: {texts:?}"
        );
    }

    #[test]
    fn rich_gear_persists_across_generation_reset() {
        let mut state = State::default();
        state.set_rich_gear(true, true, false);
        let card1 = Card {
            generation: 1,
            recording: true,
            recovery: false,
            show_lab_action: false,
            speaking: false,
            caption: "",
            text: "",
            status: "Listening",
        };
        state.update(&card1, 0.1, 0.05, true);
        assert!(state.rich_gear, "rich_gear must persist across first generation transition");
        assert!(state.quiet_mode, "quiet_mode must persist across first generation transition");
        assert!(!state.sounds, "sounds must persist across first generation transition");

        let card2 = Card { generation: 2, ..card1 };
        state.update(&card2, 0.2, 0.05, true);
        assert!(state.rich_gear, "rich_gear must persist across subsequent generation transition");
        assert!(state.quiet_mode, "quiet_mode must persist across subsequent generation transition");
        assert!(!state.sounds, "sounds must persist across subsequent generation transition");
    }
}
