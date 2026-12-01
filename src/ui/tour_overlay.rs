//! Interactive 4-rect cutout Spotlight tour overlay painted in `egui::Order::Foreground`.
//!
//! Leaves the spotlighted widget 100% live and clickable through the cutout hole while dimming the
//! surrounding viewport, framing the target with a crisp `2px` `p.accent` focus border (respecting
//! reduced motion), and auto-positioning a floating callout card inside the viewport bounds.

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
const CALLOUT_EST_H: f32 = 168.0;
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
    actions: &mut Vec<UiAction>,
) {
    let Some(card) = tour_state.active_card() else {
        return;
    };
    let screen = ctx.screen_rect();
    if !screen.is_positive() {
        return;
    }

    let scrim_col = p.spotlight_scrim();
    let target_rect = registry
        .rect_of(&card.target_id)
        .map(|r| r.expand(4.0).intersect(screen))
        .filter(|r| r.is_positive());

    // Paint the 4 cutout scrim rects (or full-screen fallback scrim) on Foreground painter so the
    // hole over `target_rect` remains 100% live and clickable!
    let fg_painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("draftr-tour-scrim")));
    if let Some(cutout) = target_rect {
        for strip in compute_cutout_scrim_rects(screen, cutout) {
            fg_painter.rect_filled(strip, CornerRadius::ZERO, scrim_col);
        }
        // Subtle animated pulse halo only when animations are enabled; crisp 2px focus border always.
        if animated {
            let t = ctx.input(|i| i.time);
            let pulse = (0.5 + 0.5 * (t * 3.2).sin()) as f32;
            let halo_alpha = (36.0 + 48.0 * pulse).round() as u8;
            let halo_col = Color32::from_rgba_unmultiplied(
                p.accent.r(),
                p.accent.g(),
                p.accent.b(),
                halo_alpha,
            );
            fg_painter.rect_stroke(
                cutout.expand(2.5 + pulse * 1.5),
                CornerRadius::same(11),
                Stroke::new(2.0_f32, halo_col),
                StrokeKind::Outside,
            );
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
        fg_painter.rect_stroke(
            cutout,
            CornerRadius::same(9),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    } else {
        fg_painter.rect_filled(screen, CornerRadius::ZERO, scrim_col);
    }

    // Floating callout card in Foreground order above the scrim.
    let card_w = (screen.width() - VIEWPORT_PAD * 2.0).clamp(CALLOUT_MIN_W, CALLOUT_MAX_W);
    let callout_pos = compute_callout_pos(screen, target_rect, vec2(card_w, CALLOUT_EST_H));

    egui::Area::new(Id::new("draftr-tour-callout"))
        .order(Order::Foreground)
        .fixed_pos(callout_pos)
        .constrain(true)
        .show(ctx, |ui| {
            Frame::default()
                .fill(p.tour_callout_fill())
                .stroke(Stroke::new(1.5_f32, p.accent))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(16, 14))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_black_alpha(if p.dark { 140 } else { 52 }),
                })
                .show(ui, |ui| {
                    ui.set_width(card_w - 32.0);
                    // Header row: step counter pill + Painter close button
                    ui.horizontal(|ui| {
                        let badge_text = if card.is_ad_hoc {
                            "Spotlight".to_owned()
                        } else {
                            format!("Step {} of {}", card.step_num, card.total_steps)
                        };
                        Frame::default()
                            .fill(blend(p.tour_callout_fill(), p.accent, if p.dark { 0.20 } else { 0.14 }))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(badge_text)
                                        .size(11.5)
                                        .strong()
                                        .color(p.fg),
                                );
                            });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (x_r, x_resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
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
                                actions.push(UiAction::TourSkip);
                            }
                        });
                    });

                    ui.add_space(8.0);
                    ui.label(RichText::new(&card.title).size(15.5).strong().color(p.fg));
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(&card.body).size(13.0).color(p.muted)).wrap());
                    ui.add_space(12.0);

                    // Footer buttons: Skip on left; Back + Next/Done on right.
                    ui.horizontal(|ui| {
                        if !card.is_ad_hoc && widgets::ghost_btn(ui, p, "Skip", true).clicked() {
                            actions.push(UiAction::TourSkip);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let is_last = card.is_ad_hoc || card.step_num >= card.total_steps;
                            if is_last {
                                if widgets::primary_btn(ui, p, "Done", true).clicked() {
                                    actions.push(UiAction::TourFinish);
                                }
                            } else if widgets::primary_btn(ui, p, "Next", true).clicked() {
                                actions.push(UiAction::TourNext);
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
                render_tour_overlay(ctx, &p, &tour, &reg, false, &mut actions);
            },
        );
        assert!(!out.shapes.is_empty(), "active tour overlay must paint scrim and callout shapes");
    }
}
