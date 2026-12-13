//! Interactive 4-rect cutout Spotlight tour overlay.
//!
//! Paints the dimmed 4-rect cutout scrim and target focus ring on `egui::Order::Middle` (above all
//! `Order::Background` panels, strictly below `Order::Foreground` popups and callouts) so the
//! spotlighted widget remains 100% live and clickable through the cutout hole while the floating
//! instruction card (`egui::Order::Foreground`) stays completely undimmed, illuminated, and framed
//! with a matching `2px` `p.accent` focus border and halo.
//!
//! Note: `egui::layers::GraphicLayers::drain` drains unregistered `ctx.layer_painter` layers
//! *after* `Area` layers within the same `Order`, so keeping the scrim in `Order::Middle` prevents
//! it from ever painting over the `Order::Foreground` instruction card.

use crate::theme::{blend, Palette};
use crate::tour::{TourRegistry, TourState};
use crate::ui::widgets;
use crate::ui::UiAction;
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Frame, Id, LayerId, Margin, Order, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Vec2,
};

const CALLOUT_MAX_W: f32 = 340.0;
const CALLOUT_MIN_W: f32 = 240.0;
const CALLOUT_EST_H: f32 = 215.0;
const CALLOUT_WITH_SAMPLE_EST_H: f32 = 255.0;
const VIEWPORT_PAD: f32 = 12.0;
const CUTOUT_GAP: f32 = 12.0;

/// Compute a non-clipping screen position for the floating Spotlight callout card.
/// Tries below -> above -> right -> left of `target`, falling back to centered when no target
/// rect is present or the viewport is tight.
pub fn compute_callout_pos(screen: Rect, target: Option<Rect>, card_size: Vec2) -> Pos2 {
    let min_x = screen.left() + VIEWPORT_PAD;
    let max_x = (screen.right() - VIEWPORT_PAD - card_size.x).max(min_x);
    let min_y = screen.top() + VIEWPORT_PAD;
    let max_y = (screen.bottom() - VIEWPORT_PAD - card_size.y).max(min_y);

    let clamp = |p: Pos2| pos2(p.x.clamp(min_x, max_x), p.y.clamp(min_y, max_y));

    let Some(t) = target else {
        return clamp(pos2(
            screen.center().x - card_size.x * 0.5,
            screen.center().y - card_size.y * 0.5,
        ));
    };

    // 1. Below target
    let below_y = t.bottom() + CUTOUT_GAP;
    if below_y + card_size.y <= screen.bottom() - VIEWPORT_PAD {
        return clamp(pos2(t.center().x - card_size.x * 0.5, below_y));
    }

    // 2. Above target
    let above_y = t.top() - CUTOUT_GAP - card_size.y;
    if above_y >= screen.top() + VIEWPORT_PAD {
        return clamp(pos2(t.center().x - card_size.x * 0.5, above_y));
    }

    // 3. Right of target
    let right_x = t.right() + CUTOUT_GAP;
    if right_x + card_size.x <= screen.right() - VIEWPORT_PAD {
        return clamp(pos2(right_x, t.center().y - card_size.y * 0.5));
    }

    // 4. Left of target
    let left_x = t.left() - CUTOUT_GAP - card_size.x;
    if left_x >= screen.left() + VIEWPORT_PAD {
        return clamp(pos2(left_x, t.center().y - card_size.y * 0.5));
    }

    // 5. Safe centered fallback (e.g. narrow 480x760 Compact viewport with huge target)
    clamp(pos2(
        screen.center().x - card_size.x * 0.5,
        screen.bottom() - VIEWPORT_PAD - card_size.y,
    ))
}

/// Compute the 4 dark scrim rectangles surrounding `cutout` inside `screen`:
/// `[top, bottom, left, right]`. Any zero-area strip is omitted.
pub fn compute_cutout_scrim_rects(screen: Rect, cutout: Rect) -> Vec<Rect> {
    let c = cutout.intersect(screen);
    if !c.is_positive() {
        return vec![screen];
    }
    let candidates = [
        // Top strip across full screen width
        Rect::from_min_max(screen.min, pos2(screen.right(), c.top())),
        // Bottom strip across full screen width
        Rect::from_min_max(pos2(screen.left(), c.bottom()), screen.max),
        // Left strip bounded vertically by cutout
        Rect::from_min_max(pos2(screen.left(), c.top()), pos2(c.left(), c.bottom())),
        // Right strip bounded vertically by cutout
        Rect::from_min_max(pos2(c.right(), c.top()), pos2(screen.right(), c.bottom())),
    ];
    candidates
        .into_iter()
        .filter(|r| r.width() > 0.5 && r.height() > 0.5)
        .collect()
}

/// Paint the Spotlight tour overlay (4-rect interactive cutout scrim + crisp `2px` accent border
/// + auto-positioned floating callout card) when `tour_state.active` is true.
pub fn render_tour_overlay(
    ctx: &egui::Context,
    p: &Palette,
    tour_state: &TourState,
    registry: &TourRegistry,
    animated: bool,
    can_load_lab_sample: bool,
    actions: &mut Vec<UiAction>,
) {
    let focus_step_key = Id::new("draftr_tour_focus_step");
    let focus_pass_key = Id::new("draftr_tour_focus_pass");
    let primary_btn_temp_key = Id::new(crate::ui::TOUR_PRIMARY_BTN_ID);
    let Some(mut card) = tour_state.active_card() else {
        ctx.data_mut(|d| {
            d.remove::<(String, String)>(focus_step_key);
            d.remove::<u64>(focus_pass_key);
            d.remove::<Id>(primary_btn_temp_key);
        });
        return;
    };
    // A saved meeting or an installed input component may not exist yet.
    if tour_state.release_version.is_some() {
        let shown = |id| registry.rect_of(id).is_some();
        let alternate = match card.target_id.as_str() {
            "scratchpad.dictate" if shown("scratchpad.create") => Some((
                "Create or open a note",
                "Choose + New note or open an existing note. In the editor, Dictate here adds speech to the end of your note.",
            )),
            "scratchpad.dictate" if shown("scratchpad.recording") => Some((
                "Dictation is running",
                "Stop dictation ends the current recording. When idle, this button lets you dictate into the open note.",
            )),
            "meetings.record" if shown("meetings.busy") => Some((
                "A meeting is already in progress",
                "Draftr is recording or preparing a summary. You can browse saved meetings without starting a new recording.",
            )),
            "meetings.list" if shown("meetings.empty") => Some((
                "Your first meeting",
                "There are no saved meetings yet. Start first meeting records a real meeting. You can leave this guide without recording.",
            )),
            "meetings.reader" if shown("meetings.empty") => Some((
                "Where your notes will appear",
                "After you save a meeting, select it here to read Summary & Tasks, My Notes and Transcript.",
            )),
            "meetings.reader" if shown("meetings.filtered") => Some((
                "No meetings match this filter",
                "Clear the search or choose another folder, then select a meeting to see its notes and transcript.",
            )),
            "settings.live_setup" if shown("settings.setup_missing") => Some((
                "Windows setup is unavailable",
                "This copy is missing the setup files. The complete Draftr Windows download includes them.",
            )),
            "settings.live_setup" if shown("settings.needs_keys") => Some((
                "Choose a shortcut before setup",
                "In Settings → General, assign a keyboard combination to either dictation hotkey. Then return here and choose Set up.",
            )),
            _ => None,
        };
        if let Some((title, body)) = alternate {
            card.title = title.to_owned();
            card.body = body.to_owned();
        }
    }
    let screen = ctx.screen_rect();
    if !screen.is_positive() {
        return;
    }

    let scrim_col = p.spotlight_scrim();
    let target_rect = registry
        .rect_of(&card.target_id)
        .map(|r| r.expand(4.0).intersect(screen))
        .filter(|r| r.is_positive());

    // Paint the 4 cutout scrim rects (or full-screen fallback scrim) as interactable `Order::Middle`
    // `Area`s so dimmed background controls cannot be clicked through the scrim while the hole over
    // `target_rect` remains 100% live and clickable and the `Order::Foreground` instruction callout
    // card stays strictly above the scrim and brightly illuminated.
    let pulse = if animated && crate::ui::main_window_visible(ctx) {
        let t = ctx.input(|i| i.time);
        ctx.request_repaint_after(std::time::Duration::from_millis(40));
        Some((0.5 + 0.5 * (t * 3.2).sin()) as f32)
    } else {
        None
    };
    let scrim_strips = match target_rect {
        Some(cutout) => compute_cutout_scrim_rects(screen, cutout),
        None => vec![screen],
    };
    let mut scrim_clicked = false;
    let primary_clicked = ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Primary));
    for (strip_idx, strip) in scrim_strips.into_iter().enumerate() {
        let area = egui::Area::new(Id::new(("draftr-tour-scrim", strip_idx)))
            .order(Order::Middle)
            .fixed_pos(strip.min)
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .interactable(true)
            .show(ctx, |ui| {
                // Use Sense::hover() (not Sense::click()) so dimmed scrim strips block pointer clicks
                // without inserting unnamed focus stops into keyboard Tab order.
                let (r, resp) = ui.allocate_exact_size(strip.size(), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::ZERO, scrim_col);
                resp.contains_pointer() && primary_clicked
            });
        if area.inner || area.response.clicked() {
            scrim_clicked = true;
        }
    }
    if scrim_clicked {
        actions.push(UiAction::TourSkip);
    }
    if let Some(cutout) = target_rect {
        let scrim_painter =
            ctx.layer_painter(LayerId::new(Order::Middle, Id::new("draftr-tour-scrim")));
        // Subtle animated pulse halo when animations are enabled; crisp 2px focus border always.
        if let Some(pulse) = pulse {
            let halo_alpha = (36.0 + 48.0 * pulse).round() as u8;
            let halo_col = Color32::from_rgba_unmultiplied(
                p.accent.r(),
                p.accent.g(),
                p.accent.b(),
                halo_alpha,
            );
            scrim_painter.rect_stroke(
                cutout.expand(2.5 + pulse * 1.5),
                CornerRadius::same(11),
                Stroke::new(2.0_f32, halo_col),
                StrokeKind::Outside,
            );
        }
        scrim_painter.rect_stroke(
            cutout,
            CornerRadius::same(9),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }

    // Floating callout card in Foreground order above the scrim.
    let show_sample_btn = card.sample_action
        == Some(crate::tour::TourSampleAction::LoadLabSamplePrompt)
        && can_load_lab_sample;
    let card_w = (screen.width() - VIEWPORT_PAD * 2.0).clamp(CALLOUT_MIN_W, CALLOUT_MAX_W);
    let height_key = Id::new((
        "draftr_tour_callout_h",
        card.target_id.as_str(),
        show_sample_btn,
        card_w.round() as i32,
    ));
    let fallback_h = if show_sample_btn {
        CALLOUT_WITH_SAMPLE_EST_H
    } else {
        CALLOUT_EST_H
    };
    let est_h = ctx
        .data(|d| d.get_temp::<f32>(height_key))
        .unwrap_or(fallback_h)
        .max(120.0);
    let mut callout_pos = compute_callout_pos(screen, target_rect, vec2(card_w, est_h));
    // Leave room below the reply delay selector for the open list of seconds.
    if card.target_id == "settings.reply_delay" {
        if let Some(target) = target_rect {
            let above = target.top() - CUTOUT_GAP - est_h;
            if above >= screen.top() + VIEWPORT_PAD {
                callout_pos.y = above;
            }
        }
    }

    let mut primary_btn_id: Option<Id> = None;
    let mut tour_closing = scrim_clicked;
    let area_resp = egui::Area::new(Id::new("draftr-tour-callout"))
        .order(Order::Foreground)
        .fixed_pos(callout_pos)
        .constrain(true)
        .fade_in(false)
        .show(ctx, |ui| {
            Frame::default()
                .fill(p.tour_callout_fill())
                .stroke(Stroke::new(2.0_f32, p.accent))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(16, 14))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 22,
                    spread: 1,
                    color: Color32::from_black_alpha(if p.dark { 170 } else { 68 }),
                })
                .show(ui, |ui| {
                    ui.set_width(card_w - 32.0);
                    // Header row: step counter pill + Painter close button
                    ui.horizontal(|ui| {
                        let badge_fill = blend(
                            p.tour_callout_fill(),
                            p.accent,
                            if p.dark { 0.20 } else { 0.14 },
                        );
                        Frame::default()
                            .fill(badge_fill)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&card.badge_label)
                                        .size(11.5)
                                        .strong()
                                        .color(Palette::ensure_text_aa(p.fg, badge_fill, p.fg)),
                                );
                            });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (x_r, x_resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                            x_resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    "Close tour",
                                )
                            });
                            if x_resp.has_focus() {
                                ui.painter().rect_stroke(
                                    x_r.expand(2.0),
                                    CornerRadius::same(5),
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
                                .on_hover_text("Close tour (Esc)")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                tour_closing = true;
                                actions.push(UiAction::TourSkip);
                            }
                        });
                    });

                    ui.add_space(8.0);
                    ui.label(RichText::new(&card.title).size(15.5).strong().color(p.fg));
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(&card.body).size(13.0).color(p.muted)).wrap());
                    if show_sample_btn {
                        ui.add_space(8.0);
                        if widgets::secondary_btn(ui, p, "Load sample prompt", true)
                            .on_hover_text("Load an example prompt into your empty Draft so you can test Engineer or Check")
                            .clicked()
                        {
                            actions.push(UiAction::TourLoadLabSample);
                        }
                    }
                    ui.add_space(12.0);

                    // Footer buttons: Skip on left; Back + Next/Done on right.
                    ui.horizontal(|ui| {
                        if !card.is_ad_hoc && widgets::ghost_btn(ui, p, "Skip", true).clicked() {
                            tour_closing = true;
                            actions.push(UiAction::TourSkip);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let is_last = card.is_ad_hoc || card.step_num >= card.total_steps;
                            let primary_resp = ui
                                .push_id(crate::ui::TOUR_PRIMARY_BTN_ID, |ui| {
                                    widgets::primary_btn(
                                        ui,
                                        p,
                                        if is_last { "Done" } else { "Next" },
                                        true,
                                    )
                                })
                                .inner;
                            primary_btn_id = Some(primary_resp.id);
                            if primary_resp.clicked() {
                                if is_last {
                                    tour_closing = true;
                                    actions.push(UiAction::TourFinish);
                                } else {
                                    actions.push(UiAction::TourNext);
                                }
                            }
                            if !card.is_ad_hoc && card.step_num > 1 {
                                ui.add_space(4.0);
                                if widgets::secondary_btn(ui, p, "Back", true).clicked() {
                                    actions.push(UiAction::TourPrev);
                                }
                            }
                        });
                    });
                });
        });
    let callout_rect = area_resp.response.rect;
    if callout_rect.is_positive() && callout_rect.width() > 40.0 {
        let (halo_alpha, expand_px) = if let Some(pulse) = pulse {
            ((42.0 + 46.0 * pulse).round() as u8, 2.5 + pulse * 1.5)
        } else {
            (54_u8, 2.5_f32)
        };
        let halo_col = Color32::from_rgba_unmultiplied(
            p.accent.r(),
            p.accent.g(),
            p.accent.b(),
            halo_alpha,
        );
        ctx.layer_painter(area_resp.response.layer_id).rect_stroke(
            callout_rect.expand(expand_px),
            CornerRadius::same(14),
            Stroke::new(2.0_f32, halo_col),
            StrokeKind::Outside,
        );
    }
    if tour_closing {
        ctx.data_mut(|d| {
            d.remove::<(String, String)>(focus_step_key);
            d.remove::<u64>(focus_pass_key);
            d.remove::<Id>(primary_btn_temp_key);
        });
    } else if let Some(primary_id) = primary_btn_id {
        let step_key = (card.target_id.clone(), card.badge_label.clone());
        let pass_nr = ctx.cumulative_pass_nr();
        let prev_step = ctx.data(|d| d.get_temp::<(String, String)>(focus_step_key));
        let prev_pass = ctx.data(|d| d.get_temp::<u64>(focus_pass_key));
        let reopened = prev_pass.is_none_or(|prev| pass_nr > prev.saturating_add(1));
        ctx.data_mut(|d| {
            d.insert_temp(primary_btn_temp_key, primary_id);
            d.insert_temp(focus_step_key, step_key.clone());
            d.insert_temp(focus_pass_key, pass_nr);
        });
        if reopened || prev_step.as_ref() != Some(&step_key) {
            ctx.memory_mut(|m| m.request_focus(primary_id));
        }
    }

    let measured_h = callout_rect.height();
    if measured_h.is_finite() && measured_h > 40.0 {
        let prev_h = ctx.data(|d| d.get_temp::<f32>(height_key));
        ctx.data_mut(|d| {
            d.insert_temp(height_key, measured_h);
            d.insert_temp(Id::new("draftr-tour-callout-rect"), area_resp.response.rect);
        });
        if prev_h.is_none_or(|old| (old - measured_h).abs() > 1.0) {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeId;

    #[test]
    fn cutout_scrim_leaves_center_hole_and_covers_four_sides() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0));
        let cutout = Rect::from_min_size(pos2(200.0, 150.0), vec2(180.0, 60.0));
        let strips = compute_cutout_scrim_rects(screen, cutout);
        assert_eq!(strips.len(), 4);
        for strip in &strips {
            assert!(
                !strip.contains(cutout.center()),
                "scrim strip {strip:?} must not cover target center"
            );
        }
    }

    #[test]
    fn callout_pos_never_clips_outside_viewport_in_compact_or_desk() {
        let card = vec2(320.0, 168.0);
        for screen in [
            Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0)),
            Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0)),
        ] {
            for target in [
                None,
                Some(Rect::from_min_size(pos2(10.0, 10.0), vec2(120.0, 40.0))),
                Some(Rect::from_min_size(pos2(screen.right() - 100.0, screen.bottom() - 60.0), vec2(90.0, 50.0))),
                Some(Rect::from_min_size(pos2(20.0, 20.0), vec2(screen.width() - 40.0, screen.height() - 40.0))),
            ] {
                let p = compute_callout_pos(screen, target, card);
                assert!(p.x >= screen.left() + VIEWPORT_PAD - 0.1);
                assert!(p.y >= screen.top() + VIEWPORT_PAD - 0.1);
                assert!(p.x + card.x <= screen.right() - VIEWPORT_PAD + 0.1);
                assert!(p.y + card.y <= screen.bottom() - VIEWPORT_PAD + 0.1);
            }
        }
    }

    #[test]
    fn render_tour_overlay_renders_cleanly_in_headless_ctx() {
        let ctx = egui::Context::default();
        let p = ThemeId::ClassicBlueprint.palette();
        let mut tour = TourState::default();
        let _ = tour.start_guided();
        let reg = TourRegistry::new();
        reg.register("dictate.puck", Rect::from_min_size(pos2(120.0, 140.0), vec2(120.0, 48.0)));
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                ..Default::default()
            },
            |ctx| {
                render_tour_overlay(ctx, &p, &tour, &reg, false, true, &mut actions);
            },
        );
        assert!(!out.shapes.is_empty(), "active tour overlay must paint scrim and callout shapes");

        // Release tour renders custom badge label, optional Load sample prompt button, and
        // positions its callout strictly above pinned footer buttons without overlapping them.
        let mut r_tour = TourState::default();
        let _ = r_tour.start_release_tour("1.14.3").unwrap();
        let _ = r_tour.next().unwrap();
        let _ = r_tour.next().unwrap(); // lab.engineer
        let eng_rect = Rect::from_min_size(pos2(24.0, 660.0), vec2(96.0, 32.0));
        let r_reg = TourRegistry::new();
        r_reg.register("lab.engineer", eng_rect);
        let mut r_actions = Vec::new();
        for _ in 0..2 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    render_tour_overlay(ctx, &p, &r_tour, &r_reg, false, true, &mut r_actions);
                },
            );
        }
        let callout_r = ctx
            .data(|d| d.get_temp::<Rect>(Id::new("draftr-tour-callout-rect")))
            .expect("callout rect recorded");
        assert!(
            callout_r.bottom() <= eng_rect.expand(4.0).top(),
            "callout {callout_r:?} must stay above spotlighted Engineer cutout {:?}",
            eng_rect.expand(4.0)
        );
    }

    #[test]
    fn tour_callout_paints_above_spotlight_scrim_and_stays_undimmed() {
        let assert_callout_above_scrim = |tour: &TourState, reg: &TourRegistry, label: &str| {
            let ctx = egui::Context::default();
            let p = ThemeId::ClassicBlueprint.palette();
            let mut actions = Vec::new();
            let mut out = egui::FullOutput::default();
            for frame in 0..2 {
                out = ctx.run(
                    egui::RawInput {
                        time: Some(frame as f64),
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 720.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        render_tour_overlay(ctx, &p, tour, reg, true, true, &mut actions);
                    },
                );
            }
            let callout_rect = ctx
                .data(|d| d.get_temp::<Rect>(Id::new("draftr-tour-callout-rect")))
                .expect("callout rect must be recorded");
            assert!(callout_rect.is_positive(), "{label}: callout rect must be positive");

            let scrim_col = p.spotlight_scrim();
            let callout_fill = p.tour_callout_fill();
            let mut scrim_indices = Vec::new();
            let mut callout_bg_indices = Vec::new();
            let mut callout_text_indices = Vec::new();

            fn visit_shape(
                idx: usize,
                shape: &egui::Shape,
                scrim_col: Color32,
                callout_fill: Color32,
                callout_rect: Rect,
                scrim_indices: &mut Vec<usize>,
                callout_bg_indices: &mut Vec<usize>,
                callout_text_indices: &mut Vec<usize>,
            ) {
                match shape {
                    egui::Shape::Vec(v) => {
                        for s in v {
                            visit_shape(
                                idx,
                                s,
                                scrim_col,
                                callout_fill,
                                callout_rect,
                                scrim_indices,
                                callout_bg_indices,
                                callout_text_indices,
                            );
                        }
                    }
                    egui::Shape::Rect(r) => {
                        if r.fill == scrim_col {
                            scrim_indices.push(idx);
                        } else if r.fill == callout_fill && r.rect.width() >= 200.0 {
                            callout_bg_indices.push(idx);
                        }
                    }
                    egui::Shape::Text(t) => {
                        if callout_rect.expand(4.0).contains(t.pos) {
                            callout_text_indices.push(idx);
                        }
                    }
                    _ => {}
                }
            }

            for (idx, clipped) in out.shapes.iter().enumerate() {
                visit_shape(
                    idx,
                    &clipped.shape,
                    scrim_col,
                    callout_fill,
                    callout_rect,
                    &mut scrim_indices,
                    &mut callout_bg_indices,
                    &mut callout_text_indices,
                );
            }

            let last_scrim = *scrim_indices
                .last()
                .expect("spotlight scrim shapes must be painted");
            let first_callout_bg = *callout_bg_indices
                .first()
                .expect("callout background rect must be painted");
            assert!(
                !callout_text_indices.is_empty(),
                "{label}: callout text shapes must be painted inside {callout_rect:?}"
            );
            assert!(
                last_scrim < first_callout_bg,
                "{label}: spotlight scrim (idx {last_scrim}) painted AFTER callout background (idx {first_callout_bg}), dimming the instruction card!"
            );
            for &ti in &callout_text_indices {
                assert!(
                    last_scrim < ti,
                    "{label}: spotlight scrim (idx {last_scrim}) painted AFTER callout text (idx {ti})!"
                );
            }
        };

        // 1. Built-in guided tour step 1 (dictate.puck)
        let mut guided = TourState::default();
        let _ = guided.start_guided();
        let reg1 = TourRegistry::new();
        reg1.register("dictate.puck", Rect::from_min_size(pos2(260.0, 48.0), vec2(74.0, 74.0)));
        assert_callout_above_scrim(&guided, &reg1, "guided-tour");

        // 2. v1.17.0 release walkthrough step 1 (scratchpad.editor)
        let mut rel = TourState::default();
        let _ = rel.start_release_tour("1.17.0").unwrap();
        let reg2 = TourRegistry::new();
        reg2.register(
            "scratchpad.editor",
            Rect::from_min_size(pos2(460.0, 140.0), vec2(470.0, 520.0)),
        );
        assert_callout_above_scrim(&rel, &reg2, "release-walkthrough-1.17.0");
    }

    #[test]
    fn dimmed_scrim_intercepts_clicks_and_emits_tour_skip_without_passing_through() {
        let ctx = egui::Context::default();
        let p = ThemeId::ClassicBlueprint.palette();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0));
        let mut tour = TourState::default();
        let _ = tour.start_guided();
        let reg = TourRegistry::new();
        let dimmed_rect = Rect::from_min_size(pos2(24.0, 24.0), vec2(120.0, 32.0));
        let target_rect = Rect::from_min_size(pos2(360.0, 180.0), vec2(120.0, 36.0));
        reg.register("dictate.puck", target_rect);

        let run_frame = |ctx: &egui::Context,
                         tour: &TourState,
                         reg: &TourRegistry,
                         events: Vec<egui::Event>|
         -> (bool, bool, Vec<UiAction>) {
            let mut dimmed_clicked = false;
            let mut target_clicked = false;
            let mut actions = Vec::new();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if ui
                            .put(dimmed_rect, egui::Button::new("Dimmed action"))
                            .clicked()
                        {
                            dimmed_clicked = true;
                        }
                        if ui
                            .put(target_rect, egui::Button::new("Spotlight target"))
                            .clicked()
                        {
                            target_clicked = true;
                        }
                    });
                    render_tour_overlay(ctx, &p, tour, reg, false, false, &mut actions);
                },
            );
            (dimmed_clicked, target_clicked, actions)
        };

        // Warmup so scrim Areas and panel rects register.
        let _ = run_frame(&ctx, &tour, &reg, Vec::new());

        // Clicking a dimmed button outside the cutout must be absorbed by the Order::Middle scrim
        // and emit UiAction::TourSkip without clicking the dimmed control.
        let dimmed_pos = dimmed_rect.center();
        let mut saw_dimmed_click = false;
        let mut saw_skip = false;
        for pressed in [true, false] {
            let (d_click, _, acts) = run_frame(
                &ctx,
                &tour,
                &reg,
                vec![
                    egui::Event::PointerMoved(dimmed_pos),
                    egui::Event::PointerButton {
                        pos: dimmed_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            saw_dimmed_click |= d_click;
            saw_skip |= acts.iter().any(|a| matches!(a, UiAction::TourSkip));
        }
        assert!(
            !saw_dimmed_click,
            "dimmed control behind scrim must not receive clicks"
        );
        assert!(
            saw_skip,
            "clicking dimmed scrim strip must emit UiAction::TourSkip"
        );

        // Clicking inside the cutout hole must still reach the live spotlighted target without skipping.
        let target_pos = target_rect.center();
        let mut saw_target_click = false;
        let mut saw_cutout_skip = false;
        for pressed in [true, false] {
            let (_, t_click, acts) = run_frame(
                &ctx,
                &tour,
                &reg,
                vec![
                    egui::Event::PointerMoved(target_pos),
                    egui::Event::PointerButton {
                        pos: target_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            saw_target_click |= t_click;
            saw_cutout_skip |= acts.iter().any(|a| matches!(a, UiAction::TourSkip));
        }
        assert!(
            saw_target_click,
            "spotlighted widget inside cutout hole must remain clickable"
        );
        assert!(
            !saw_cutout_skip,
            "clicking inside the cutout hole must not emit TourSkip"
        );

        // Full-screen fallback scrim (when target_rect is None) also intercepts clicks and emits TourSkip.
        let empty_reg = TourRegistry::new();
        let _ = run_frame(&ctx, &tour, &empty_reg, Vec::new());
        let mut fallback_dimmed_click = false;
        let mut fallback_skip = false;
        for pressed in [true, false] {
            let (d_click, _, acts) = run_frame(
                &ctx,
                &tour,
                &empty_reg,
                vec![
                    egui::Event::PointerMoved(dimmed_pos),
                    egui::Event::PointerButton {
                        pos: dimmed_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            fallback_dimmed_click |= d_click;
            fallback_skip |= acts.iter().any(|a| matches!(a, UiAction::TourSkip));
        }
        assert!(
            !fallback_dimmed_click,
            "fallback full-screen scrim must block dimmed background clicks"
        );
        assert!(
            fallback_skip,
            "clicking fallback full-screen scrim must emit UiAction::TourSkip"
        );

        // Keyboard Tab traversal must never focus any of the dimmed scrim strips.
        let mut tab_events = Vec::new();
        for _ in 0..8 {
            tab_events.push(egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            let (_, _, acts) = run_frame(&ctx, &tour, &reg, tab_events.split_off(0));
            assert!(
                !acts.iter().any(|a| matches!(a, UiAction::TourSkip)),
                "Tab traversal while tour scrim is active must not silently emit TourSkip"
            );
            let focused = ctx.memory(|m| m.focused());
            for strip_idx in 0..4usize {
                let area_id = Id::new(("draftr-tour-scrim", strip_idx));
                assert_ne!(
                    focused,
                    Some(area_id),
                    "Dimmed scrim strip {strip_idx} must not enter keyboard Tab focus order"
                );
            }
        }
    }

    #[test]
    fn tour_overlay_focuses_primary_button_on_open_and_step_change() {
        let ctx = egui::Context::default();
        let p = ThemeId::ClassicBlueprint.palette();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0));
        let mut tour = TourState::default();
        let _ = tour.start_guided();
        let reg = TourRegistry::new();
        reg.register("dictate.puck", Rect::from_min_size(pos2(120.0, 140.0), vec2(120.0, 48.0)));

        let run_step = |ctx: &egui::Context, tour: &TourState| -> Id {
            let mut actions = Vec::new();
            let mut other_id = Id::NULL;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        other_id = ui.button("Other focusable").id;
                    });
                    render_tour_overlay(ctx, &p, tour, &reg, false, true, &mut actions);
                },
            );
            other_id
        };

        // Opening tour requests focus on the primary Next/Done button.
        let other_focus_id = run_step(&ctx, &tour);
        let primary_id = ctx
            .data(|d| d.get_temp::<Id>(Id::new(crate::ui::TOUR_PRIMARY_BTN_ID)))
            .expect("primary tour button ID must be recorded");
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(primary_id),
            "opening tour must focus the primary Next/Done button"
        );

        // Staying on the same step must not steal focus away after user moves focus elsewhere.
        ctx.memory_mut(|m| m.request_focus(other_focus_id));
        let _ = run_step(&ctx, &tour);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(other_focus_id),
            "unchanged tour step must not steal focus on subsequent frames"
        );

        // Advancing to the next step must place focus back on the primary button.
        let _ = tour.next();
        let _ = run_step(&ctx, &tour);
        let step2_primary_id = ctx
            .data(|d| d.get_temp::<Id>(Id::new(crate::ui::TOUR_PRIMARY_BTN_ID)))
            .expect("step 2 primary tour button ID must be recorded");
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(step2_primary_id),
            "advancing tour step must focus the primary Next/Done button"
        );

        // Closing tour clears draftr_tour_focus_step so reopening on step 1 focuses again.
        tour.skip();
        let _ = run_step(&ctx, &tour);
        assert!(
            ctx.data(|d| d.get_temp::<(String, String)>(Id::new("draftr_tour_focus_step")))
                .is_none(),
            "inactive tour must clear draftr_tour_focus_step"
        );
        let _ = tour.start_guided();
        ctx.memory_mut(|m| m.request_focus(other_focus_id));
        let _ = run_step(&ctx, &tour);
        let reopened_primary_id = ctx
            .data(|d| d.get_temp::<Id>(Id::new(crate::ui::TOUR_PRIMARY_BTN_ID)))
            .expect("reopened tour primary button ID must be recorded");
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(reopened_primary_id),
            "reopening tour must focus the primary button again"
        );
    }
}
