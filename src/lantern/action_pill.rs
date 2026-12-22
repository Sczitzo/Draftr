//! Candidate A: Lantern Voice & Action Pill (`384×114` steady non-focus-stealing overlay).
//!
//! Opens on `3x` primary hotkey (`Right Ctrl`) preserving Tap #1's target window/control.
//! Uses 100% pure-Rust `egui::Painter` with WCAG AA semantic `Palette` tokens, Sotto-inspired
//! 3D mechanical keycaps and 5-bar center-peaked vocal formant meter, and inline Safe Reply
//! Draft review so incoming emails are never overwritten.

use crate::theme::{blend, Palette};
use crate::Page;
use crate::ui::widgets::{self, KeycapStyle};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind,
};
use std::time::Instant;

pub const ACTION_PILL_WIDTH: f32 = 384.0;
pub const ACTION_PILL_HEIGHT: f32 = 114.0;
const PILL_RADIUS: u8 = 12;
const CHIP_RADIUS: u8 = 7;

#[derive(Clone, Debug, Default)]
pub struct ActionPillState {
    pub open: bool,
    pub page: u8,
    pub target: Option<crate::winput::Target>,
    pub target_label: String,
    pub reply_draft: Option<String>,
    pub speaking_demo: bool,
    pub feedback: Option<(String, Instant)>,
}

impl ActionPillState {
    pub fn open_for_target(&mut self, target: Option<crate::winput::Target>) {
        self.open = true;
        self.page = 0;
        self.target = target;
        self.target_label = target
            .and_then(crate::winput::Target::app_name)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Active app".to_owned());
        self.reply_draft = None;
        self.speaking_demo = false;
    }

    pub fn open_reply_review(&mut self, draft: String, target: Option<crate::winput::Target>) {
        self.open = true;
        self.target = target.or(self.target);
        if self.target_label.is_empty() {
            self.target_label = self
                .target
                .and_then(crate::winput::Target::app_name)
                .unwrap_or_else(|| "Active app".to_owned());
        }
        self.reply_draft = Some(draft);
        self.speaking_demo = false;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.page = 0;
        self.reply_draft = None;
        self.speaking_demo = false;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionPillAction {
    None,
    StartVoice,
    Preset {
        label: &'static str,
        instruction: &'static str,
        review_only: bool,
    },
    AskScreen,
    FlipPage(u8),
    OpenPage(Page),
    OpenSnippetLauncher,
    SendToLab,
    ToggleQuiet,
    CopyReplyDraft,
    InsertReplyDraft,
    CloseReplyReview,
    Dismiss,
}

#[derive(Clone, Copy)]
pub(crate) struct ActionPillColors {
    pub surface: Color32,
    pub border: Color32,
    pub orb_bg: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_text_on_surface: Color32,
    pub chip_bg: Color32,
    pub chip_hover_bg: Color32,
    pub chip_hover_fg: Color32,
    pub chip_fg: Color32,
    pub chip_border: Color32,
    pub chip_gold_border: Color32,
    pub badge_bg: Color32,
    pub badge_fg: Color32,
    pub inset_bg: Color32,
    pub inset_fg: Color32,
}

impl ActionPillColors {
    pub(crate) fn from_palette(p: &Palette) -> Self {
        let surface = p.surface;
        let orb_bg = p.bg;
        let fg = Palette::ensure_text_aa(p.fg, surface, p.fg);
        let muted = Palette::ensure_text_aa(p.muted, surface, fg);
        let accent_text_on_surface = Palette::ensure_text_aa(p.accent, surface, fg);
        let chip_bg = if p.dark {
            blend(p.surface, p.surface2, 0.72)
        } else {
            blend(p.surface, p.bg, 0.45)
        };
        let chip_fg = Palette::ensure_text_aa(p.fg, chip_bg, p.fg);
        let chip_hover_bg = p.accent;
        let chip_hover_fg = Palette::ensure_text_aa(p.accent_fg, chip_hover_bg, p.bg);
        let badge_bg = if p.dark {
            blend(p.bg, p.accent, 0.14)
        } else {
            blend(p.surface, p.accent, 0.14)
        };
        let badge_fg = Palette::ensure_text_aa(p.accent, badge_bg, fg);
        let inset_bg = p.bg;
        let inset_fg = Palette::ensure_text_aa(p.fg, inset_bg, p.fg);
        Self {
            surface,
            border: p.accent,
            orb_bg,
            fg,
            muted,
            accent: p.accent,
            accent_text_on_surface,
            chip_bg,
            chip_hover_bg,
            chip_hover_fg,
            chip_fg,
            chip_border: p.line,
            chip_gold_border: p.accent,
            badge_bg,
            badge_fg,
            inset_bg,
            inset_fg,
        }
    }
}

#[derive(Clone, Copy)]
enum ChipSpec {
    Preset {
        label: &'static str,
        instruction: &'static str,
        review_only: bool,
        accent_border: bool,
    },
    AskScreen,
    More,
    Snippets,
    Scratch,
    ToLab,
    Quiet,
    Meetings,
    Back,
}

const PAGE0_CHIPS: [ChipSpec; 6] = [
    ChipSpec::Preset {
        label: "Polish",
        instruction: "Fix grammar, spelling, punctuation, and clarity while preserving meaning and tone.",
        review_only: false,
        accent_border: true,
    },
    ChipSpec::Preset {
        label: "Concise",
        instruction: "Make this more concise and direct while keeping every key fact.",
        review_only: false,
        accent_border: false,
    },
    ChipSpec::Preset {
        label: "Bullets",
        instruction: "Convert this into clear, scannable bullet points preserving all facts.",
        review_only: false,
        accent_border: false,
    },
    ChipSpec::Preset {
        label: "Reply...",
        instruction: "Draft a clear, natural, polite reply to this message. Output only the reply body.",
        review_only: true,
        accent_border: true,
    },
    ChipSpec::AskScreen,
    ChipSpec::More,
];

const PAGE1_CHIPS: [ChipSpec; 6] = [
    ChipSpec::Snippets,
    ChipSpec::Scratch,
    ChipSpec::ToLab,
    ChipSpec::Quiet,
    ChipSpec::Meetings,
    ChipSpec::Back,
];

fn chip_label(spec: ChipSpec) -> &'static str {
    match spec {
        ChipSpec::Preset { label, .. } => label,
        ChipSpec::AskScreen => "Ask",
        ChipSpec::More => "More",
        ChipSpec::Snippets => "Snippets",
        ChipSpec::Scratch => "Scratch",
        ChipSpec::ToLab => "To Lab",
        ChipSpec::Quiet => "Quiet",
        ChipSpec::Meetings => "Meetings",
        ChipSpec::Back => "Back",
    }
}

/// Computes exact horizontal `[min_x, max_x]` bounds for 6 chips inside `row_rect` with zero clipping.
pub(crate) fn layout_six_chip_rects(row_rect: Rect, weights: [f32; 6]) -> [Rect; 6] {
    let gap = 4.0_f32;
    let total_w = (row_rect.width() - gap * 5.0).max(60.0);
    let sum: f32 = weights.iter().sum::<f32>().max(1.0);
    let mut out = [Rect::NOTHING; 6];
    let mut x = row_rect.left();
    for (i, w_weight) in weights.iter().enumerate() {
        let w = if i == 5 {
            (row_rect.right() - x).max(10.0)
        } else {
            (total_w * (*w_weight / sum)).floor()
        };
        out[i] = Rect::from_min_max(pos2(x, row_rect.top()), pos2((x + w).min(row_rect.right()), row_rect.bottom()));
        x += w + gap;
    }
    out
}

/// Paints Sotto-inspired 5-bar center-peaked vocal formant equalizer centered inside `orb_rect`.
pub(crate) fn paint_formant_equalizer(
    painter: &egui::Painter,
    orb_rect: Rect,
    colors: &ActionPillColors,
    speaking: bool,
    t: f64,
    audio_level: f32,
) {
    let center = orb_rect.center();
    let r = (orb_rect.width().min(orb_rect.height()) * 0.5).max(8.0);
    painter.circle_filled(center, r, colors.orb_bg);
    painter.circle_stroke(center, r, Stroke::new(1.5_f32, colors.border));

    let energy = if speaking {
        audio_level.clamp(0.25, 1.0)
    } else {
        0.0
    };
    let base_heights = [5.0_f32, 9.0, 14.0, 9.0, 5.0];
    let offsets = [-8.0_f32, -4.0, 0.0, 4.0, 8.0];
    for i in 0..5 {
        let wave = if speaking {
            let phase = (t * 7.5 + i as f64 * 1.15).sin() as f32;
            (phase * 0.5 + 0.5) * 6.0 * energy
        } else {
            0.0
        };
        let h = (base_heights[i] + wave).clamp(4.0, (r * 1.3).min(20.0));
        let x = center.x + offsets[i];
        let color = if i == 2 { colors.fg } else { colors.accent };
        let width = if i == 2 { 2.1_f32 } else { 1.7_f32 };
        painter.line_segment(
            [pos2(x, center.y - h * 0.5), pos2(x, center.y + h * 0.5)],
            Stroke::new(width, color),
        );
    }
}

fn paint_chevron(painter: &egui::Painter, center: Pos2, right: bool, color: Color32) {
    let dx = if right { 2.2 } else { -2.2 };
    let pts = [
        pos2(center.x - dx, center.y - 3.2),
        pos2(center.x + dx, center.y),
        pos2(center.x - dx, center.y + 3.2),
    ];
    painter.line_segment([pts[0], pts[1]], Stroke::new(1.5_f32, color));
    painter.line_segment([pts[1], pts[2]], Stroke::new(1.5_f32, color));
}

fn paint_close_x(painter: &egui::Painter, center: Pos2, color: Color32) {
    let d = 3.5;
    painter.line_segment(
        [pos2(center.x - d, center.y - d), pos2(center.x + d, center.y + d)],
        Stroke::new(1.6_f32, color),
    );
    painter.line_segment(
        [pos2(center.x + d, center.y - d), pos2(center.x - d, center.y + d)],
        Stroke::new(1.6_f32, color),
    );
}

fn paint_corner_star_ticks(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = color.gamma_multiply(0.65);
    for pt in [
        pos2(rect.left() + 7.5, rect.top() + 7.5),
        pos2(rect.right() - 7.5, rect.top() + 7.5),
        pos2(rect.left() + 7.5, rect.bottom() - 7.5),
        pos2(rect.right() - 7.5, rect.bottom() - 7.5),
    ] {
        painter.line_segment([pos2(pt.x - 2.5, pt.y), pos2(pt.x + 2.5, pt.y)], Stroke::new(0.9_f32, c));
        painter.line_segment([pos2(pt.x, pt.y - 2.5), pos2(pt.x, pt.y + 2.5)], Stroke::new(0.9_f32, c));
    }
}

/// Renders Candidate A inside a `384×114` area (used by both the floating `WS_EX_NOACTIVATE`
/// viewport and the inline `--ux-preview` / `--screenshot` showcase).
#[allow(clippy::too_many_arguments)]
pub fn draw_action_pill_in_ui(
    ui: &mut egui::Ui,
    p: &Palette,
    state: &ActionPillState,
    hotkey_label: &str,
    quiet_mode: bool,
    t: f64,
    audio_level: f32,
) -> ActionPillAction {
    let colors = ActionPillColors::from_palette(p);
    let (pill_rect, _) =
        ui.allocate_exact_size(vec2(ACTION_PILL_WIDTH, ACTION_PILL_HEIGHT), Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(pill_rect, CornerRadius::same(PILL_RADIUS), colors.surface);
    painter.rect_stroke(
        pill_rect,
        CornerRadius::same(PILL_RADIUS),
        Stroke::new(1.5_f32, colors.border),
        StrokeKind::Inside,
    );
    if p.dark {
        paint_corner_star_ticks(painter, pill_rect, colors.accent);
    }

    let inner = pill_rect.shrink2(vec2(12.0, 10.0));
    let mut action = ActionPillAction::None;

    if let Some(draft) = state.reply_draft.as_deref() {
        // Safe Reply Draft Review & Insert view (never overwrites incoming email)
        let header_rect = Rect::from_min_max(inner.min, pos2(inner.right(), inner.top() + 22.0));
        let badge_rect = Rect::from_min_size(header_rect.min, vec2(154.0, 20.0));
        painter.rect_filled(badge_rect, CornerRadius::same(5), colors.badge_bg);
        painter.rect_stroke(
            badge_rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, colors.border),
            StrokeKind::Inside,
        );
        painter.text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            "AI Reply · Safe Review",
            FontId::proportional(11.5),
            colors.badge_fg,
        );

        let close_rect = Rect::from_min_size(
            pos2(header_rect.right() - 22.0, header_rect.top()),
            vec2(22.0, 22.0),
        );
        let close_resp = ui.interact(close_rect, ui.id().with("ap_rev_close"), Sense::click());
        close_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Close reply review"));
        if close_resp.hovered() {
            painter.rect_filled(close_rect, CornerRadius::same(5), colors.chip_bg);
        }
        paint_close_x(painter, close_rect.center(), if close_resp.hovered() { colors.fg } else { colors.muted });
        if close_resp.clicked() {
            return ActionPillAction::CloseReplyReview;
        }

        let draft_rect = Rect::from_min_max(
            pos2(inner.left(), header_rect.bottom() + 6.0),
            pos2(inner.right(), header_rect.bottom() + 34.0),
        );
        painter.rect_filled(draft_rect, CornerRadius::same(6), colors.inset_bg);
        painter.rect_stroke(
            draft_rect,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, colors.chip_border),
            StrokeKind::Inside,
        );
        let collapsed: String = draft.split_whitespace().collect::<Vec<_>>().join(" ");
        let preview_text: String = if collapsed.chars().count() > 54 {
            format!("{}…", collapsed.chars().take(53).collect::<String>())
        } else {
            collapsed
        };
        let draft_clip = painter.with_clip_rect(draft_rect.shrink2(vec2(6.0, 2.0)));
        draft_clip.text(
            pos2(draft_rect.left() + 8.0, draft_rect.center().y),
            Align2::LEFT_CENTER,
            preview_text,
            FontId::proportional(12.0),
            colors.inset_fg,
        );

        let btn_row = Rect::from_min_max(
            pos2(inner.left(), inner.bottom() - 28.0),
            inner.max,
        );
        let gap = 6.0;
        let w1 = 108.0;
        let w2 = 136.0;
        let w3 = (btn_row.width() - w1 - w2 - gap * 2.0).max(60.0);
        let rects = [
            Rect::from_min_size(btn_row.min, vec2(w1, btn_row.height())),
            Rect::from_min_size(pos2(btn_row.left() + w1 + gap, btn_row.top()), vec2(w2, btn_row.height())),
            Rect::from_min_size(pos2(btn_row.left() + w1 + w2 + gap * 2.0, btn_row.top()), vec2(w3, btn_row.height())),
        ];
        let labels = ["Copy Draft", "Insert at Cursor", "Back"];
        let acts = [
            ActionPillAction::CopyReplyDraft,
            ActionPillAction::InsertReplyDraft,
            ActionPillAction::CloseReplyReview,
        ];
        for i in 0..3 {
            let r = rects[i];
            let resp = ui.interact(r, ui.id().with(("ap_rev_btn", i)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, labels[i]));
            let primary = i == 0;
            let hovered = resp.hovered();
            let (bg, fg, border) = if primary || hovered {
                (colors.chip_hover_bg, colors.chip_hover_fg, colors.chip_hover_bg)
            } else if i == 1 {
                (colors.chip_bg, colors.chip_fg, colors.chip_gold_border)
            } else {
                (colors.chip_bg, colors.chip_fg, colors.chip_border)
            };
            painter.rect_filled(r, CornerRadius::same(CHIP_RADIUS), bg);
            painter.rect_stroke(r, CornerRadius::same(CHIP_RADIUS), Stroke::new(1.0_f32, border), StrokeKind::Inside);
            painter.text(r.center(), Align2::CENTER_CENTER, labels[i], FontId::proportional(12.0), fg);
            if resp.clicked() {
                action = acts[i].clone();
            }
        }
        return action;
    }

    // Row 1: Voice Command Orb + 3D Keycap + Target Badge + Close X
    let row1 = Rect::from_min_max(inner.min, pos2(inner.right(), inner.top() + 46.0));
    let close_rect = Rect::from_min_size(
        pos2(row1.right() - 22.0, row1.center().y - 11.0),
        vec2(22.0, 22.0),
    );
    let close_resp = ui.interact(close_rect, ui.id().with("ap_close"), Sense::click());
    close_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Dismiss Action Pill"));
    if close_resp.hovered() {
        painter.rect_filled(close_rect, CornerRadius::same(5), colors.chip_bg);
    }
    paint_close_x(painter, close_rect.center(), if close_resp.hovered() { colors.fg } else { colors.muted });
    if close_resp.clicked() {
        return ActionPillAction::Dismiss;
    }

    let target_text: String = if state.target_label.chars().count() > 11 {
        format!("{}…", state.target_label.chars().take(10).collect::<String>())
    } else if state.target_label.is_empty() {
        "Active app".to_owned()
    } else {
        state.target_label.clone()
    };
    let badge_gal = painter.layout_no_wrap(target_text.clone(), FontId::proportional(11.0), colors.badge_fg);
    let badge_w = (badge_gal.size().x + 12.0).clamp(42.0, 82.0);
    let badge_rect = Rect::from_min_size(
        pos2(close_rect.left() - 6.0 - badge_w, row1.center().y - 10.0),
        vec2(badge_w, 20.0),
    );
    painter.rect_filled(badge_rect, CornerRadius::same(5), colors.badge_bg);
    painter.rect_stroke(badge_rect, CornerRadius::same(5), Stroke::new(1.0_f32, colors.border), StrokeKind::Inside);
    painter
        .with_clip_rect(badge_rect.shrink2(vec2(4.0, 1.0)))
        .text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            target_text,
            FontId::proportional(11.0),
            colors.badge_fg,
        );

    let voice_rect = Rect::from_min_max(row1.min, pos2(badge_rect.left() - 8.0, row1.bottom()));
    let voice_resp = ui.interact(voice_rect, ui.id().with("ap_voice"), Sense::click());
    voice_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Speak command edit or reply")
    });
    if voice_resp.hovered() {
        painter.rect_filled(voice_rect.expand2(vec2(3.0, 1.0)), CornerRadius::same(8), colors.chip_bg.gamma_multiply(0.55));
    }

    let orb_rect = Rect::from_min_size(
        pos2(voice_rect.left(), voice_rect.center().y - 17.0),
        vec2(34.0, 34.0),
    );
    paint_formant_equalizer(painter, orb_rect, &colors, state.speaking_demo, t, audio_level);

    let text_x = orb_rect.right() + 9.0;
    let top_y = voice_rect.top() + 13.0;
    let sub_y = voice_rect.top() + 31.0;

    if state.speaking_demo {
        painter.text(
            pos2(text_x, top_y),
            Align2::LEFT_CENTER,
            "0:04  Listening for edit…",
            FontId::monospace(12.0),
            colors.accent_text_on_surface,
        );
        painter.text(
            pos2(text_x, sub_y),
            Align2::LEFT_CENTER,
            "Focus kept · Release to run",
            FontId::proportional(11.5),
            colors.muted,
        );
    } else {
        let hold_gal = painter.layout_no_wrap("Hold".into(), FontId::proportional(12.0), colors.fg);
        let hold_w = hold_gal.size().x;
        painter.galley(pos2(text_x, top_y - hold_gal.size().y * 0.5), hold_gal, colors.fg);
        let hk_display = if hotkey_label.trim().is_empty() { "Right Ctrl" } else { hotkey_label };
        let cap_x = text_x + hold_w + 5.0;
        let cap_max_w = (voice_rect.right() - cap_x - 52.0).max(58.0);
        let cap_used_w = widgets::paint_shortcut_keycaps_left(
            painter,
            pos2(cap_x, top_y),
            p,
            hk_display,
            KeycapStyle::MINI,
            Some(cap_max_w),
        );
        let tail_x = cap_x + cap_used_w + 5.0;
        if tail_x + 36.0 <= voice_rect.right() {
            painter.text(
                pos2(tail_x, top_y),
                Align2::LEFT_CENTER,
                "to speak",
                FontId::proportional(12.0),
                colors.fg,
            );
        }
        let sub_text = state
            .feedback
            .as_ref()
            .filter(|(_, at)| at.elapsed().as_secs() < 4)
            .map_or("Zero focus steal · 0 ms chips", |(msg, _)| msg.as_str());
        painter.text(
            pos2(text_x, sub_y),
            Align2::LEFT_CENTER,
            sub_text,
            FontId::proportional(11.5),
            colors.muted,
        );
    }

    if voice_resp.clicked() {
        return ActionPillAction::StartVoice;
    }

    // Row 2: 6 unclipped chips (Page 0 or Page 1) inside steady 384x114 bounds
    let row2 = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 30.0), inner.max);
    let specs = if state.page == 0 { &PAGE0_CHIPS } else { &PAGE1_CHIPS };
    let weights = if state.page == 0 {
        [1.0, 1.12, 1.05, 1.12, 0.78, 1.05]
    } else {
        [1.18, 1.05, 0.98, 0.88, 1.18, 0.95]
    };
    let chip_rects = layout_six_chip_rects(row2, weights);

    for (idx, (&spec, &rect)) in specs.iter().zip(chip_rects.iter()).enumerate() {
        let lbl = chip_label(spec);
        let resp = ui.interact(rect, ui.id().with(("ap_chip", state.page, idx)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, lbl));
        let hovered = resp.hovered();
        let is_quiet_on = matches!(spec, ChipSpec::Quiet) && quiet_mode;
        let is_accent_edge = matches!(
            spec,
            ChipSpec::Preset { accent_border: true, .. } | ChipSpec::Back
        );
        let (bg, fg, border) = if hovered || is_quiet_on {
            (colors.chip_hover_bg, colors.chip_hover_fg, colors.chip_hover_bg)
        } else if is_accent_edge {
            (colors.chip_bg, colors.chip_fg, colors.chip_gold_border)
        } else {
            (colors.chip_bg, colors.chip_fg, colors.chip_border)
        };
        painter.rect_filled(rect, CornerRadius::same(CHIP_RADIUS), bg);
        painter.rect_stroke(rect, CornerRadius::same(CHIP_RADIUS), Stroke::new(1.0_f32, border), StrokeKind::Inside);

        match spec {
            ChipSpec::More => {
                painter.text(
                    pos2(rect.center().x - 4.0, rect.center().y),
                    Align2::CENTER_CENTER,
                    lbl,
                    FontId::proportional(11.5),
                    fg,
                );
                paint_chevron(painter, pos2(rect.right() - 8.5, rect.center().y), true, fg);
            }
            ChipSpec::Back => {
                paint_chevron(painter, pos2(rect.left() + 8.5, rect.center().y), false, fg);
                painter.text(
                    pos2(rect.center().x + 4.0, rect.center().y),
                    Align2::CENTER_CENTER,
                    lbl,
                    FontId::proportional(11.5),
                    fg,
                );
            }
            _ => {
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    lbl,
                    FontId::proportional(11.5),
                    fg,
                );
            }
        }

        if resp.clicked() {
            action = match spec {
                ChipSpec::Preset { label, instruction, review_only, .. } => ActionPillAction::Preset {
                    label,
                    instruction,
                    review_only,
                },
                ChipSpec::AskScreen => ActionPillAction::AskScreen,
                ChipSpec::More => ActionPillAction::FlipPage(1),
                ChipSpec::Snippets => ActionPillAction::OpenSnippetLauncher,
                ChipSpec::Scratch => ActionPillAction::OpenPage(Page::Scratchpad),
                ChipSpec::ToLab => ActionPillAction::SendToLab,
                ChipSpec::Quiet => ActionPillAction::ToggleQuiet,
                ChipSpec::Meetings => ActionPillAction::OpenPage(Page::Meetings),
                ChipSpec::Back => ActionPillAction::FlipPage(0),
            };
        }
    }

    action
}

/// Top-level viewport draw wrapper for the floating `WS_EX_NOACTIVATE` Lantern Action Pill.
#[allow(clippy::too_many_arguments)]
pub fn draw_action_pill_viewport(
    ctx: &egui::Context,
    p: &Palette,
    state: &ActionPillState,
    hotkey_label: &str,
    quiet_mode: bool,
    t: f64,
    audio_level: f32,
) -> ActionPillAction {
    let mut action = ActionPillAction::None;
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            action = draw_action_pill_in_ui(ui, p, state, hotkey_label, quiet_mode, t, audio_level);
        });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{contrast_ratio, ThemeId};

    #[test]
    fn action_pill_bounds_are_steady_and_all_six_chips_fit_without_overlap() {
        let row = Rect::from_min_size(pos2(12.0, 74.0), vec2(ACTION_PILL_WIDTH - 24.0, 30.0));
        for weights in [
            [1.0, 1.12, 1.05, 1.12, 0.78, 1.05],
            [1.18, 1.05, 0.98, 0.88, 1.18, 0.95],
        ] {
            let rects = layout_six_chip_rects(row, weights);
            for (i, r) in rects.iter().enumerate() {
                assert!(r.left() >= row.left() - 0.01, "chip {i} clipped left");
                assert!(r.right() <= row.right() + 0.01, "chip {i} clipped right");
                assert!(r.width() >= 36.0, "chip {i} too narrow: {}", r.width());
                if i > 0 {
                    assert!(
                        r.left() >= rects[i - 1].right() + 3.5,
                        "chip {i} overlapped chip {}",
                        i - 1
                    );
                }
            }
        }
    }

    #[test]
    fn action_pill_meets_wcag_aa_contrast_across_all_themes() {
        for theme in ThemeId::ALL {
            let pal = theme.palette();
            let c = ActionPillColors::from_palette(&pal);
            let pairs = [
                ("fg/surface", c.fg, c.surface),
                ("muted/surface", c.muted, c.surface),
                ("accent/surface", c.accent_text_on_surface, c.surface),
                ("chip_fg/chip_bg", c.chip_fg, c.chip_bg),
                ("chip_hover_fg/chip_hover_bg", c.chip_hover_fg, c.chip_hover_bg),
                ("badge_fg/badge_bg", c.badge_fg, c.badge_bg),
                ("inset_fg/inset_bg", c.inset_fg, c.inset_bg),
            ];
            for (name, fg, bg) in pairs {
                let ratio = contrast_ratio(fg, bg);
                assert!(
                    ratio >= 4.5,
                    "{:?} ActionPill {name} contrast {ratio:.2} < 4.5",
                    theme
                );
            }
        }
    }

    #[test]
    fn action_pill_renders_page0_page1_and_safe_reply_review_without_panic() {
        let ctx = egui::Context::default();
        let pal = ThemeId::MidnightBeacon.palette();
        let mut state = ActionPillState::default();
        state.open_for_target(None);
        for page in [0u8, 1u8] {
            state.page = page;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                let act = draw_action_pill_viewport(ctx, &pal, &state, "Right Ctrl", false, 0.25, 0.4);
                assert_eq!(act, ActionPillAction::None);
            });
        }
        state.open_reply_review("Thanks Jessica, Tuesday at 7pm works great.".into(), None);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let act = draw_action_pill_viewport(ctx, &pal, &state, "Right Ctrl", true, 0.5, 0.0);
            assert_eq!(act, ActionPillAction::None);
        });
    }

    #[test]
    fn action_pill_page1_snippets_chip_emits_open_snippet_launcher() {
        let ctx = egui::Context::default();
        let pal = ThemeId::MidnightBeacon.palette();
        let mut state = ActionPillState::default();
        state.open_for_target(None);
        state.page = 1;
        // Row 2 chip 0 ("Snippets") is at the left side of the bottom row inside 384x114
        let click_pos = pos2(36.0, 88.0);
        let run = |events: Vec<egui::Event>| {
            let mut got = ActionPillAction::None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        pos2(0.0, 0.0),
                        vec2(ACTION_PILL_WIDTH, ACTION_PILL_HEIGHT),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    got = draw_action_pill_viewport(ctx, &pal, &state, "Right Ctrl", false, 0.25, 0.0);
                },
            );
            got
        };
        let _ = run(vec![]);
        let _ = run(vec![
            egui::Event::PointerMoved(click_pos),
            egui::Event::PointerButton {
                pos: click_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        let act = run(vec![
            egui::Event::PointerMoved(click_pos),
            egui::Event::PointerButton {
                pos: click_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert_eq!(act, ActionPillAction::OpenSnippetLauncher);
    }
}
