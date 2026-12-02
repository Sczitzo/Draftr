//! Shared pure-Rust egui design system widgets for Draftr.
//!
//! Matches Draftr's visual grammar across all WCAG AA themes:
//! - Rounded bordered cards (`12 px` radius)
//! - Border-inline legend frames (`frame_titled` left-aligned & `hotkey_card` centered)
//! - Crisp pill toggles, unified dropdown combos, stat cards with Painter sparklines,
//!   compact 6×2 bold 3-band theme tiles, and miniature layout thumbnails.

use crate::theme::{blend, LayoutId, Palette, ThemeId};
use base64::Engine as _;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, ColorImage, ComboBox, CornerRadius, FontFamily, FontId,
    Frame, Id, Margin, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, Vec2,
};
use std::collections::{hash_map::DefaultHasher, HashMap, VecDeque};
use std::hash::{Hash, Hasher};

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Mic,
    Lab,
    Meetings,
    History,
    Settings,
    Power,
    Search,
    Scratchpad,
    Tasks,
    Insights,
    Transforms,
    Dictionary,
    Style,
    Help,
    CollapseLeft,
    CollapseRight,
    Folder,
    Sparkle,
    Check,
    ChevronDown,
    More,
    Star,
    Pin,
    Play,
    Copy,
    Plug,
}

#[allow(dead_code)]
pub fn page_icon(page: crate::app::Page) -> Icon {
    match page {
        crate::app::Page::Dictate => Icon::Mic,
        crate::app::Page::Lab => Icon::Lab,
        crate::app::Page::Meetings => Icon::Meetings,
        crate::app::Page::Scratchpad => Icon::Scratchpad,
        crate::app::Page::Tasks => Icon::Tasks,
        crate::app::Page::Insights => Icon::Insights,
        crate::app::Page::Transforms => Icon::Transforms,
        crate::app::Page::Dictionary => Icon::Dictionary,
        crate::app::Page::Style => Icon::Style,
        crate::app::Page::Settings => Icon::Settings,
        crate::app::Page::Help => Icon::Help,
    }
}

pub fn draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 16.0;
    let st = Stroke::new((1.5 * s).clamp(1.2, 2.2), color);
    match icon {
        Icon::Mic => {
            let cap = Rect::from_center_size(pos2(c.x, c.y - 2.2 * s), vec2(4.8 * s, 7.2 * s));
            painter.rect_stroke(cap, CornerRadius::same((2.4 * s).round() as u8), st, StrokeKind::Inside);
            let pts: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let a = std::f32::consts::PI * (i as f32 / 10.0);
                    pos2(c.x - a.cos() * 4.5 * s, c.y - 0.6 * s + a.sin() * 4.2 * s)
                })
                .collect();
            painter.add(Shape::line(pts, st));
            painter.line_segment([pos2(c.x, c.y + 3.6 * s), pos2(c.x, c.y + 6.2 * s)], st);
            painter.line_segment([pos2(c.x - 2.6 * s, c.y + 6.2 * s), pos2(c.x + 2.6 * s, c.y + 6.2 * s)], st);
        }
        Icon::Lab => {
            painter.line_segment([pos2(c.x - 2.4 * s, c.y - 6.0 * s), pos2(c.x + 2.4 * s, c.y - 6.0 * s)], st);
            let body = vec![
                pos2(c.x - 1.4 * s, c.y - 5.8 * s),
                pos2(c.x - 1.4 * s, c.y - 1.4 * s),
                pos2(c.x - 5.2 * s, c.y + 5.2 * s),
                pos2(c.x + 5.2 * s, c.y + 5.2 * s),
                pos2(c.x + 1.4 * s, c.y - 1.4 * s),
                pos2(c.x + 1.4 * s, c.y - 5.8 * s),
            ];
            painter.add(Shape::line(body, st));
        }
        Icon::Meetings => {
            let box_r = Rect::from_center_size(pos2(c.x, c.y + 0.5 * s), vec2(11.0 * s, 9.0 * s));
            painter.rect_stroke(box_r, CornerRadius::same((2.0 * s).round() as u8), st, StrokeKind::Inside);
            painter.line_segment([pos2(box_r.left() + 2.2 * s, c.y - 1.0 * s), pos2(box_r.right() - 2.2 * s, c.y - 1.0 * s)], st);
            painter.line_segment([pos2(box_r.left() + 2.2 * s, c.y + 2.0 * s), pos2(box_r.right() - 4.0 * s, c.y + 2.0 * s)], st);
        }
        Icon::History => {
            painter.circle_stroke(c, 5.8 * s, st);
            painter.line_segment([c, pos2(c.x, c.y - 3.3 * s)], st);
            painter.line_segment([c, pos2(c.x + 2.6 * s, c.y + 1.4 * s)], st);
        }
        Icon::Settings => {
            painter.circle_stroke(c, 2.4 * s, st);
            painter.circle_stroke(c, 5.2 * s, st);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sn, cs) = a.sin_cos();
                painter.line_segment(
                    [pos2(c.x + cs * 5.0 * s, c.y + sn * 5.0 * s), pos2(c.x + cs * 6.8 * s, c.y + sn * 6.8 * s)],
                    st,
                );
            }
        }
        Icon::Power => {
            let pts: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + 0.65 + (i as f32 / 14.0) * (std::f32::consts::TAU - 1.3);
                    pos2(c.x + a.cos() * 5.2 * s, c.y + a.sin() * 5.2 * s)
                })
                .collect();
            painter.add(Shape::line(pts, st));
            painter.line_segment([pos2(c.x, c.y - 6.2 * s), pos2(c.x, c.y - 0.8 * s)], st);
        }
        Icon::Search => {
            painter.circle_stroke(pos2(c.x - 1.2 * s, c.y - 1.2 * s), 4.2 * s, st);
            painter.line_segment([pos2(c.x + 1.9 * s, c.y + 1.9 * s), pos2(c.x + 5.6 * s, c.y + 5.6 * s)], st);
        }
        Icon::Scratchpad => {
            let pad = Rect::from_center_size(c, vec2(10.0 * s, 11.6 * s));
            painter.rect_stroke(pad, CornerRadius::same((2.0 * s).round() as u8), st, StrokeKind::Inside);
            painter.line_segment([pos2(pad.left() + 2.4 * s, c.y - 2.6 * s), pos2(pad.right() - 2.4 * s, c.y - 2.6 * s)], st);
            painter.line_segment([pos2(pad.left() + 2.4 * s, c.y + 0.2 * s), pos2(pad.right() - 2.4 * s, c.y + 0.2 * s)], st);
            painter.line_segment([pos2(pad.left() + 2.4 * s, c.y + 3.0 * s), pos2(pad.right() - 4.4 * s, c.y + 3.0 * s)], st);
        }
        Icon::Tasks => {
            let box_r = Rect::from_center_size(c, vec2(10.8 * s, 10.8 * s));
            painter.rect_stroke(box_r, CornerRadius::same((2.2 * s).round() as u8), st, StrokeKind::Inside);
            painter.add(Shape::line(
                vec![
                    pos2(c.x - 2.8 * s, c.y + 0.2 * s),
                    pos2(c.x - 0.6 * s, c.y + 2.5 * s),
                    pos2(c.x + 3.2 * s, c.y - 2.4 * s),
                ],
                st,
            ));
        }
        Icon::Insights => {
            painter.line_segment([pos2(c.x - 5.6 * s, c.y + 5.4 * s), pos2(c.x + 5.8 * s, c.y + 5.4 * s)], st);
            let bar_w = 2.4 * s;
            let b1 = Rect::from_min_max(pos2(c.x - 4.8 * s, c.y + 0.6 * s), pos2(c.x - 4.8 * s + bar_w, c.y + 5.0 * s));
            let b2 = Rect::from_min_max(pos2(c.x - 1.2 * s, c.y - 2.4 * s), pos2(c.x - 1.2 * s + bar_w, c.y + 5.0 * s));
            let b3 = Rect::from_min_max(pos2(c.x + 2.4 * s, c.y - 5.2 * s), pos2(c.x + 2.4 * s + bar_w, c.y + 5.0 * s));
            for b in [b1, b2, b3] {
                painter.rect_stroke(b, CornerRadius::same(1), st, StrokeKind::Inside);
            }
        }
        Icon::Transforms => {
            // Diagonal wand shaft + small 4-point glint at top-right.
            painter.line_segment([pos2(c.x - 5.2 * s, c.y + 5.2 * s), pos2(c.x + 1.8 * s, c.y - 1.8 * s)], st);
            painter.line_segment([pos2(c.x + 3.6 * s, c.y - 6.0 * s), pos2(c.x + 3.6 * s, c.y - 1.8 * s)], st);
            painter.line_segment([pos2(c.x + 1.5 * s, c.y - 3.9 * s), pos2(c.x + 5.7 * s, c.y - 3.9 * s)], st);
            painter.line_segment([pos2(c.x - 3.2 * s, c.y - 4.2 * s), pos2(c.x - 3.2 * s, c.y - 1.8 * s)], st);
            painter.line_segment([pos2(c.x - 4.4 * s, c.y - 3.0 * s), pos2(c.x - 2.0 * s, c.y - 3.0 * s)], st);
        }
        Icon::Dictionary => {
            // Open book: two symmetric pages meeting at center spine.
            let left_page = vec![
                pos2(c.x, c.y - 4.0 * s),
                pos2(c.x - 5.4 * s, c.y - 4.8 * s),
                pos2(c.x - 5.4 * s, c.y + 4.4 * s),
                pos2(c.x, c.y + 5.2 * s),
            ];
            let right_page = vec![
                pos2(c.x, c.y - 4.0 * s),
                pos2(c.x + 5.4 * s, c.y - 4.8 * s),
                pos2(c.x + 5.4 * s, c.y + 4.4 * s),
                pos2(c.x, c.y + 5.2 * s),
            ];
            painter.add(Shape::line(left_page, st));
            painter.add(Shape::line(right_page, st));
            painter.line_segment([pos2(c.x, c.y - 4.0 * s), pos2(c.x, c.y + 5.2 * s)], st);
        }
        Icon::Style => {
            // Fountain nib / pen stroke.
            let nib = vec![
                pos2(c.x + 4.8 * s, c.y - 4.8 * s),
                pos2(c.x - 2.4 * s, c.y + 2.4 * s),
                pos2(c.x - 5.2 * s, c.y + 5.2 * s),
                pos2(c.x - 2.4 * s, c.y + 5.2 * s),
                pos2(c.x + 4.8 * s, c.y - 2.0 * s),
                pos2(c.x + 4.8 * s, c.y - 4.8 * s),
            ];
            painter.add(Shape::line(nib, st));
            painter.line_segment([pos2(c.x + 1.4 * s, c.y - 3.6 * s), pos2(c.x + 3.6 * s, c.y - 1.4 * s)], st);
        }
        Icon::Help => {
            painter.circle_stroke(c, 5.8 * s, st);
            let q = vec![
                pos2(c.x - 1.8 * s, c.y - 1.8 * s),
                pos2(c.x - 1.2 * s, c.y - 3.2 * s),
                pos2(c.x + 0.8 * s, c.y - 3.2 * s),
                pos2(c.x + 1.8 * s, c.y - 1.8 * s),
                pos2(c.x + 0.2 * s, c.y - 0.1 * s),
                pos2(c.x, c.y + 1.2 * s),
            ];
            painter.add(Shape::line(q, st));
            painter.circle_filled(pos2(c.x, c.y + 3.3 * s), (1.0 * s).clamp(0.9, 1.6), color);
        }
        Icon::CollapseLeft => {
            // Double left chevron «
            for dx in [-1.8 * s, 2.4 * s] {
                painter.add(Shape::line(
                    vec![
                        pos2(c.x + dx + 2.2 * s, c.y - 3.6 * s),
                        pos2(c.x + dx - 1.4 * s, c.y),
                        pos2(c.x + dx + 2.2 * s, c.y + 3.6 * s),
                    ],
                    st,
                ));
            }
        }
        Icon::CollapseRight => {
            // Double right chevron »
            for dx in [-2.4 * s, 1.8 * s] {
                painter.add(Shape::line(
                    vec![
                        pos2(c.x + dx - 2.2 * s, c.y - 3.6 * s),
                        pos2(c.x + dx + 1.4 * s, c.y),
                        pos2(c.x + dx - 2.2 * s, c.y + 3.6 * s),
                    ],
                    st,
                ));
            }
        }
        Icon::Folder => {
            let pts = vec![
                pos2(c.x - 5.6 * s, c.y - 4.4 * s),
                pos2(c.x - 1.2 * s, c.y - 4.4 * s),
                pos2(c.x + 0.4 * s, c.y - 2.6 * s),
                pos2(c.x + 5.6 * s, c.y - 2.6 * s),
                pos2(c.x + 5.6 * s, c.y + 4.8 * s),
                pos2(c.x - 5.6 * s, c.y + 4.8 * s),
                pos2(c.x - 5.6 * s, c.y - 4.4 * s),
            ];
            painter.add(Shape::line(pts, st));
        }
        Icon::Sparkle => {
            // Crisp 4-point architectural star/sparkle.
            let pts = vec![
                pos2(c.x, c.y - 6.0 * s),
                pos2(c.x + 1.6 * s, c.y - 1.6 * s),
                pos2(c.x + 6.0 * s, c.y),
                pos2(c.x + 1.6 * s, c.y + 1.6 * s),
                pos2(c.x, c.y + 6.0 * s),
                pos2(c.x - 1.6 * s, c.y + 1.6 * s),
                pos2(c.x - 6.0 * s, c.y),
                pos2(c.x - 1.6 * s, c.y - 1.6 * s),
                pos2(c.x, c.y - 6.0 * s),
            ];
            painter.add(Shape::line(pts, st));
        }
        Icon::Check => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - 4.6 * s, c.y + 0.4 * s),
                    pos2(c.x - 1.2 * s, c.y + 3.8 * s),
                    pos2(c.x + 5.0 * s, c.y - 3.6 * s),
                ],
                st,
            ));
        }
        Icon::ChevronDown => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - 4.0 * s, c.y - 2.0 * s),
                    pos2(c.x, c.y + 2.4 * s),
                    pos2(c.x + 4.0 * s, c.y - 2.0 * s),
                ],
                st,
            ));
        }
        Icon::More => {
            let r = (1.35 * s).clamp(1.1, 2.0);
            painter.circle_filled(pos2(c.x - 4.2 * s, c.y), r, color);
            painter.circle_filled(c, r, color);
            painter.circle_filled(pos2(c.x + 4.2 * s, c.y), r, color);
        }
        Icon::Star => {
            let mut pts = Vec::with_capacity(11);
            for i in 0..=10 {
                let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let radius = if i % 2 == 0 { 5.8 * s } else { 2.5 * s };
                pts.push(pos2(c.x + angle.cos() * radius, c.y + angle.sin() * radius));
            }
            painter.add(Shape::line(pts, st));
        }
        Icon::Pin => {
            painter.line_segment([pos2(c.x - 3.0 * s, c.y - 5.2 * s), pos2(c.x + 3.0 * s, c.y - 5.2 * s)], st);
            let body = vec![
                pos2(c.x - 2.2 * s, c.y - 5.0 * s),
                pos2(c.x - 2.2 * s, c.y - 0.8 * s),
                pos2(c.x - 4.0 * s, c.y + 1.4 * s),
                pos2(c.x + 4.0 * s, c.y + 1.4 * s),
                pos2(c.x + 2.2 * s, c.y - 0.8 * s),
                pos2(c.x + 2.2 * s, c.y - 5.0 * s),
            ];
            painter.add(Shape::line(body, st));
            painter.line_segment([pos2(c.x, c.y + 1.4 * s), pos2(c.x, c.y + 6.0 * s)], st);
        }
        Icon::Play => {
            let tri = vec![
                pos2(c.x - 3.6 * s, c.y - 4.8 * s),
                pos2(c.x + 5.0 * s, c.y),
                pos2(c.x - 3.6 * s, c.y + 4.8 * s),
                pos2(c.x - 3.6 * s, c.y - 4.8 * s),
            ];
            painter.add(Shape::line(tri, st));
        }
        Icon::Copy => {
            let front = Rect::from_min_max(
                pos2(c.x - 4.8 * s, c.y - 1.6 * s),
                pos2(c.x + 2.2 * s, c.y + 5.4 * s),
            );
            painter.rect_stroke(front, CornerRadius::same((1.5 * s).round() as u8), st, StrokeKind::Inside);
            let back = vec![
                pos2(c.x - 1.8 * s, c.y - 1.6 * s),
                pos2(c.x - 1.8 * s, c.y - 5.0 * s),
                pos2(c.x + 5.0 * s, c.y - 5.0 * s),
                pos2(c.x + 5.0 * s, c.y + 2.2 * s),
                pos2(c.x + 2.2 * s, c.y + 2.2 * s),
            ];
            painter.add(Shape::line(back, st));
        }
        Icon::Plug => {
            // Two prongs + plug body + cord tail.
            painter.line_segment([pos2(c.x - 2.4 * s, c.y - 5.8 * s), pos2(c.x - 2.4 * s, c.y - 2.2 * s)], st);
            painter.line_segment([pos2(c.x + 2.4 * s, c.y - 5.8 * s), pos2(c.x + 2.4 * s, c.y - 2.2 * s)], st);
            let body = Rect::from_min_max(
                pos2(c.x - 4.2 * s, c.y - 2.2 * s),
                pos2(c.x + 4.2 * s, c.y + 2.6 * s),
            );
            painter.rect_stroke(body, CornerRadius::same((2.0 * s).round() as u8), st, StrokeKind::Inside);
            painter.line_segment([pos2(c.x, c.y + 2.6 * s), pos2(c.x, c.y + 6.0 * s)], st);
        }
    }
}

/// Draw a crisp Painter `×` close/dismiss icon (zero Unicode dingbats).
pub fn draw_close_x(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.28).clamp(3.0, 6.0);
    let st = Stroke::new(1.5_f32, color);
    painter.line_segment([pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)], st);
    painter.line_segment([pos2(c.x + r, c.y - r), pos2(c.x - r, c.y + r)], st);
}

/// Render a `Frame` whose inner layout is explicitly `top_down` so cards placed inside
/// `horizontal`, `right_to_left`, or `bottom_up` containers never inherit the parent's flow axis.
pub fn vframe(
    ui: &mut Ui,
    frame: Frame,
    add_contents: impl FnOnce(&mut Ui),
) -> egui::InnerResponse<()> {
    frame.show(ui, |ui| {
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), add_contents);
    })
}

/// Shared bounded-height singleline search/filter input with leading search icon and `24x24` clear button.
pub fn search_box(
    ui: &mut Ui,
    p: &Palette,
    query: &mut String,
    hint: &str,
    id: Option<&str>,
    clear_tip: &str,
    width: Option<f32>,
) {
    let has_text = !query.is_empty();
    Frame::default()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            let inner_w = match width {
                Some(w) => (w - 22.0).max(100.0),
                None => ui.available_width().max(120.0),
            };
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.allocate_ui_with_layout(
                vec2(inner_w, 24.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let (icon_r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    draw_icon(ui.painter(), icon_r, Icon::Search, p.faint);
                    let input_w =
                        (ui.available_width() - if has_text { 34.0 } else { 4.0 }).max(60.0);
                    let mut edit = egui::TextEdit::singleline(query)
                        .hint_text(RichText::new(hint).color(p.faint))
                        .frame(false)
                        .desired_width(input_w);
                    if let Some(id_str) = id {
                        edit = edit.id(Id::new(id_str));
                    }
                    ui.add(edit);
                    if has_text {
                        let (x_r, x_resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                        draw_close_x(
                            ui.painter(),
                            x_r.shrink(3.0),
                            if x_resp.hovered() { p.fg } else { p.muted },
                        );
                        if x_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(clear_tip)
                            .clicked()
                        {
                            query.clear();
                        }
                    }
                },
            );
        });
}

/// Shared Blueprint-styled dismissible info / tutorial banner card.
#[allow(dead_code, clippy::too_many_arguments)]
pub fn info_banner_card(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    title: &str,
    body: &str,
    cta_label: &str,
    on_cta: impl FnOnce(),
    on_dismiss: impl FnOnce(),
) -> Response {
    let mut cta_clicked = false;
    let mut dismissed = false;
    let fill = p.info_banner_fill();
    let border = blend(p.line_soft(), p.accent, if p.dark { 0.45 } else { 0.38 });
    let resp = Frame::default()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.push_id(id, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    // Left accent icon tile
                    let (icon_r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                    ui.painter().rect_filled(
                        icon_r,
                        CornerRadius::same(7),
                        blend(fill, p.accent, if p.dark { 0.18 } else { 0.14 }),
                    );
                    draw_icon(ui.painter(), icon_r.shrink(5.0), Icon::Sparkle, p.accent);
                    ui.add_space(6.0);

                    // Claim right-side actions first at Align::Min so title/body stay top-aligned with the icon
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        let (x_rect, x_resp) =
                            ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                        let x_col = if x_resp.hovered() { p.fg } else { p.muted };
                        if x_resp.hovered() {
                            ui.painter().rect_filled(
                                x_rect,
                                CornerRadius::same(6),
                                blend(fill, p.surface2, 0.7),
                            );
                        }
                        draw_close_x(ui.painter(), x_rect, x_col);
                        if x_resp
                            .on_hover_text("Dismiss tip")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            dismissed = true;
                        }
                        if !cta_label.trim().is_empty() {
                            ui.add_space(4.0);
                            if secondary_btn(ui, p, cta_label, true).clicked() {
                                cta_clicked = true;
                            }
                        }
                        ui.add_space(6.0);
                        let text_w = ui.available_width().max(110.0);
                        ui.allocate_ui_with_layout(
                            vec2(text_w, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(text_w);
                                ui.label(
                                    RichText::new(title)
                                        .size(13.5)
                                        .strong()
                                        .color(p.fg),
                                );
                                if !body.trim().is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(body).size(12.2).color(p.muted),
                                        )
                                        .wrap(),
                                    );
                                }
                            },
                        );
                    });
                });
            });
        })
        .response;
    if cta_clicked {
        on_cta();
    }
    if dismissed {
        on_dismiss();
    }
    resp
}

/// Paint the embedded Draftr Option B brand icon (cached on GPU) in header / dock slots.
pub fn brand_mark(ui: &mut Ui, _p: &Palette, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let cache_id = Id::new("draftr_brand_mark_tex");
    let tex = ui.ctx().data(|d| d.get_temp::<TextureHandle>(cache_id)).unwrap_or_else(|| {
        let rgba = crate::mark::icon_rgba(128);
        let ci = ColorImage::from_rgba_unmultiplied([128, 128], &rgba);
        let handle = ui.ctx().load_texture("draftr_brand_mark", ci, TextureOptions::LINEAR);
        ui.ctx().data_mut(|d| d.insert_temp(cache_id, handle.clone()));
        handle
    });
    egui::Image::from_texture((tex.id(), r.size())).paint_at(ui, r);
}

/// Brand wordmark font (`Sora` SemiBold), falling back cleanly to `humanist` in headless tests.
pub fn brand_font(ui: &Ui, size: f32) -> FontId {
    let has_brand = ui.fonts(|f| f.families().contains(&FontFamily::Name("brand".into())));
    let family = if has_brand { "brand" } else { "humanist" };
    FontId::new(size, FontFamily::Name(family.into()))
}

/// Paint the two-tone `Draft` + accent `r` wordmark using the embedded Sora brand font.
pub fn brand_wordmark(ui: &mut Ui, p: &Palette, size: f32) {
    let font = brand_font(ui, size);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        "Draft",
        0.0,
        egui::TextFormat {
            font_id: font.clone(),
            color: p.fg,
            ..Default::default()
        },
    );
    job.append(
        "r",
        0.0,
        egui::TextFormat {
            font_id: font,
            color: p.accent,
            ..Default::default()
        },
    );
    ui.add(egui::Label::new(job).selectable(false));
}

/// Paint whisper-faint architectural drafting grid lines behind app surfaces when enabled by the theme.
pub fn paint_canvas_grid(painter: &egui::Painter, rect: Rect, p: &Palette) {
    let Some((base, minor_w, major_w)) = p.grid else { return };
    if !rect.is_positive() {
        return;
    }
    let minor = 28.0_f32;
    let major = 112.0_f32;
    // Blend directly in sRGB space with p.bg so GPU linear-alpha compositing never blows up dark lines.
    let minor_col = blend(p.bg, base, f32::from(minor_w) / 255.0);
    let major_col = blend(p.bg, base, f32::from(major_w) / 255.0);
    let minor_st = Stroke::new(0.75_f32, minor_col);
    let major_st = Stroke::new(1.0_f32, major_col);
    let mut shapes = Vec::new();
    let mut x = (rect.left() / minor).ceil() * minor;
    while x < rect.right() {
        let is_major = ((x / major).round() * major - x).abs() < 0.5;
        shapes.push(Shape::line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            if is_major { major_st } else { minor_st },
        ));
        x += minor;
    }
    let mut y = (rect.top() / minor).ceil() * minor;
    while y < rect.bottom() {
        let is_major = ((y / major).round() * major - y).abs() < 0.5;
        shapes.push(Shape::line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            if is_major { major_st } else { minor_st },
        ));
        y += minor;
    }
    painter.extend(shapes);
}

pub fn hline(ui: &mut Ui, p: &Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0_f32, p.line));
}

pub fn hline_soft(ui: &mut Ui, p: &Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let col = if p.dark { p.line_faint() } else { p.line_soft() };
    ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0_f32, col));
}

/// Editorial serif display font (`Georgia` / `Cambria`), falling back cleanly to `humanist` in headless tests.
pub fn serif_font(ui: &Ui, size: f32) -> FontId {
    let has_serif = ui.fonts(|f| f.families().contains(&FontFamily::Name("serif".into())));
    let family = if has_serif { "serif" } else { "humanist" };
    FontId::new(size, FontFamily::Name(family.into()))
}

fn card_shadow(p: &Palette, blur: u8, offset_y: i8) -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, offset_y],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 72 } else { 22 }),
    }
}

fn corner_chord_trim(dist_from_edge: f32, radius: f32) -> f32 {
    if dist_from_edge >= radius {
        return 0.0;
    }
    let d = radius - dist_from_edge.max(0.0);
    radius - (radius * radius - d * d).max(0.0).sqrt()
}

fn drafting_grid_shapes(rect: Rect, p: &Palette) -> Vec<Shape> {
    if rect.width() <= 6.0 || rect.height() <= 6.0 {
        return Vec::new();
    }
    let radius = 12.0_f32;
    let step = 20.0_f32;
    let col = if let Some((base, _, major_a)) = p.grid {
        let a = ((u16::from(major_a) * 2) / 3).clamp(8, 24) as u8;
        Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), a)
    } else {
        p.accent.gamma_multiply(if p.dark { 0.055 } else { 0.065 })
    };
    let st = Stroke::new(1.0_f32, col);
    let mut shapes = Vec::new();
    let mut x = rect.left() + step;
    while x < rect.right() {
        let edge_d = (x - rect.left()).min(rect.right() - x);
        let trim = corner_chord_trim(edge_d, radius).max(2.0);
        if rect.top() + trim < rect.bottom() - trim {
            shapes.push(Shape::line_segment(
                [pos2(x, rect.top() + trim), pos2(x, rect.bottom() - trim)],
                st,
            ));
        }
        x += step;
    }
    let mut y = rect.top() + step;
    while y < rect.bottom() {
        let edge_d = (y - rect.top()).min(rect.bottom() - y);
        let trim = corner_chord_trim(edge_d, radius).max(2.0);
        if rect.left() + trim < rect.right() - trim {
            shapes.push(Shape::line_segment(
                [pos2(rect.left() + trim, y), pos2(rect.right() - trim, y)],
                st,
            ));
        }
        y += step;
    }
    shapes
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlueprintMotif {
    None,
    Dictate,
    Meetings,
    History,
}

fn arc_points(center: Pos2, radius: f32, start_deg: f32, end_deg: f32, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let deg = start_deg + (end_deg - start_deg) * (i as f32 / steps as f32);
            let rad = deg.to_radians();
            pos2(center.x + radius * rad.cos(), center.y + radius * rad.sin())
        })
        .collect()
}

fn push_dashed_line(shapes: &mut Vec<Shape>, a: Pos2, b: Pos2, dash: f32, gap: f32, stroke: Stroke) {
    let delta = b - a;
    let len = delta.length();
    if len <= 1.0 {
        return;
    }
    let dir = delta / len;
    let mut d = 0.0_f32;
    while d < len {
        let end = (d + dash).min(len);
        shapes.push(Shape::line_segment([a + dir * d, a + dir * end], stroke));
        d += dash + gap;
    }
}

fn blueprint_motif_shapes(rect: Rect, p: &Palette, motif: BlueprintMotif) -> Vec<Shape> {
    if motif == BlueprintMotif::None || rect.width() < 160.0 || rect.height() < 60.0 {
        return Vec::new();
    }
    let base = p.grid.map(|(c, _, _)| c).unwrap_or(p.accent);
    let comp = p.card_composite_bg();
    let ink = blend(comp, base, if p.dark { 0.14 } else { 0.16 });
    let guide = blend(comp, base, if p.dark { 0.08 } else { 0.095 });
    let ink_st = Stroke::new(0.95_f32, ink);
    let guide_st = Stroke::new(0.75_f32, guide);
    let mut shapes = Vec::new();

    // Delicate 8px L-shaped drafting crop marks inset cleanly inside corners.
    let m = 9.0_f32;
    let arm = 7.0_f32;
    for (cx, cy, sx, sy) in [
        (rect.left() + m, rect.top() + m, 1.0_f32, 1.0_f32),
        (rect.right() - m, rect.top() + m, -1.0, 1.0),
        (rect.left() + m, rect.bottom() - m, 1.0, -1.0),
        (rect.right() - m, rect.bottom() - m, -1.0, -1.0),
    ] {
        shapes.push(Shape::line_segment([pos2(cx, cy), pos2(cx + sx * arm, cy)], guide_st));
        shapes.push(Shape::line_segment([pos2(cx, cy), pos2(cx, cy + sy * arm)], guide_st));
    }

    // Subtle registration crosshair in the quiet bottom-left corner.
    let reg = pos2(rect.left() + 20.0, rect.bottom() - 20.0);
    shapes.push(Shape::circle_stroke(reg, 4.0, guide_st));
    shapes.push(Shape::line_segment([pos2(reg.x - 6.0, reg.y), pos2(reg.x + 6.0, reg.y)], guide_st));
    shapes.push(Shape::line_segment([pos2(reg.x, reg.y - 6.0), pos2(reg.x, reg.y + 6.0)], guide_st));

    let wide = rect.width() >= 520.0;

    match motif {
        BlueprintMotif::None => {}
        BlueprintMotif::Dictate => {
            if wide {
                // Drafted condenser mic schematic in the open middle-right gap (left of "ready, local speech").
                let cx = rect.right() - 216.0;
                let cy = rect.center().y + 2.0;
                push_dashed_line(&mut shapes, pos2(cx, cy - 28.0), pos2(cx, cy + 30.0), 3.0, 3.0, guide_st);
                shapes.push(Shape::rect_stroke(
                    Rect::from_center_size(pos2(cx, cy - 6.0), vec2(12.0, 22.0)),
                    CornerRadius::same(6),
                    ink_st,
                    StrokeKind::Middle,
                ));
                for dy in [-10.0_f32, -6.0, -2.0] {
                    shapes.push(Shape::line_segment([pos2(cx - 3.0, cy + dy), pos2(cx + 3.0, cy + dy)], guide_st));
                }
                shapes.push(Shape::line(arc_points(pos2(cx, cy - 4.0), 10.5, 18.0, 162.0, 12), ink_st));
                shapes.push(Shape::line_segment([pos2(cx, cy + 6.5), pos2(cx, cy + 19.0)], ink_st));
                shapes.push(Shape::line(arc_points(pos2(cx, cy + 25.0), 11.0, 220.0, 320.0, 8), ink_st));
                // Subtle radiating acoustic wave arcs
                shapes.push(Shape::line(arc_points(pos2(cx + 2.0, cy - 6.0), 15.0, -34.0, 34.0, 8), guide_st));
                shapes.push(Shape::line(arc_points(pos2(cx + 2.0, cy - 6.0), 21.0, -28.0, 28.0, 8), guide_st));
            }
            // Artist cookie #1: crisp drafted paper airplane + dotted flight trail in top-right quiet space.
            let nose = pos2(rect.right() - 22.0, rect.top() + 18.0);
            let wing_top = pos2(nose.x - 16.0, nose.y + 4.5);
            let fold = pos2(nose.x - 9.5, nose.y + 8.5);
            let wing_bot = pos2(nose.x - 5.5, nose.y + 13.0);
            shapes.push(Shape::line(vec![wing_top, nose, wing_bot, fold, wing_top], ink_st));
            shapes.push(Shape::line_segment([nose, fold], guide_st));
            for (dx, dy) in [(-18.0_f32, 14.0_f32), (-23.0, 16.5), (-28.5, 17.5)] {
                shapes.push(Shape::circle_stroke(pos2(nose.x + dx, nose.y + dy), 0.7, guide_st));
            }
        }
        BlueprintMotif::Meetings => {
            if wide {
                // Polar acoustic pattern blueprint in the open bottom-right area cleanly away from header/buttons.
                let cx = rect.right() - 102.0;
                let cy = rect.bottom() - 36.0;
                shapes.push(Shape::circle_stroke(pos2(cx, cy), 19.0, guide_st));
                shapes.push(Shape::circle_stroke(pos2(cx, cy), 11.0, guide_st));
                push_dashed_line(&mut shapes, pos2(cx - 24.0, cy), pos2(cx + 24.0, cy), 2.5, 2.5, guide_st);
                push_dashed_line(&mut shapes, pos2(cx, cy - 24.0), pos2(cx, cy + 24.0), 2.5, 2.5, guide_st);
                let mut cardioid = Vec::with_capacity(25);
                for i in 0..=24 {
                    let th = (i as f32 / 24.0) * std::f32::consts::TAU;
                    let r = 8.5 * (1.0 - 0.72 * th.sin());
                    cardioid.push(pos2(cx + r * th.cos(), cy + r * th.sin()));
                }
                shapes.push(Shape::line(cardioid, ink_st));
            }
            // Artist cookie #2: classic architect's drafting mug top-view (ring + handle loop) in bottom-right.
            let cup = pos2(rect.right() - 26.0, rect.bottom() - 23.0);
            shapes.push(Shape::circle_stroke(cup, 7.5, ink_st));
            shapes.push(Shape::circle_stroke(cup, 5.2, guide_st));
            shapes.push(Shape::line(arc_points(pos2(cup.x + 7.2, cup.y), 3.2, -70.0, 70.0, 6), ink_st));
        }
        BlueprintMotif::History => {
            // Subtle architectural scale ruler ticks along the bottom inner edge below sparklines.
            let ry = rect.bottom() - 5.5;
            let x0 = rect.left() + 36.0;
            let x1 = rect.right() - 46.0;
            if x1 > x0 + 40.0 {
                shapes.push(Shape::line_segment([pos2(x0, ry), pos2(x1, ry)], guide_st));
                let mut x = x0;
                let mut idx = 0_u32;
                while x <= x1 {
                    let h = if idx % 4 == 0 { 4.5 } else { 2.4 };
                    shapes.push(Shape::line_segment([pos2(x, ry), pos2(x, ry - h)], guide_st));
                    x += 14.0;
                    idx += 1;
                }
            }
            // Top-left drafting protractor quarter arc + tick marks.
            let pt = pos2(rect.left() + 12.0, rect.top() + 12.0);
            shapes.push(Shape::line(arc_points(pt, 20.0, 12.0, 78.0, 10), guide_st));
            for deg in [20.0_f32, 35.0, 55.0, 70.0] {
                let rad = deg.to_radians();
                shapes.push(Shape::line_segment(
                    [pos2(pt.x + 17.0 * rad.cos(), pt.y + 17.0 * rad.sin()), pos2(pt.x + 21.0 * rad.cos(), pt.y + 21.0 * rad.sin())],
                    guide_st,
                ));
            }
            // Artist cookie #3: tiny angled drafting pen nib (bottom-right) + D-wave seal (top-right).
            let tip = pos2(rect.right() - 20.0, rect.bottom() - 28.0);
            let nib = vec![
                tip,
                pos2(tip.x - 3.5, tip.y + 8.5),
                pos2(tip.x - 10.0, tip.y + 12.5),
                pos2(tip.x - 13.0, tip.y + 9.5),
                pos2(tip.x - 9.0, tip.y + 3.0),
                tip,
            ];
            shapes.push(Shape::line(nib, ink_st));
            shapes.push(Shape::line_segment([tip, pos2(tip.x - 6.0, tip.y + 6.0)], guide_st));
            let seal = pos2(rect.right() - 26.0, rect.top() + 20.0);
            shapes.push(Shape::line(arc_points(pos2(seal.x - 1.0, seal.y), 6.0, -90.0, 90.0, 8), guide_st));
            shapes.push(Shape::line_segment([pos2(seal.x - 6.0, seal.y - 2.2), pos2(seal.x - 6.0, seal.y + 2.2)], guide_st));
            shapes.push(Shape::line_segment([pos2(seal.x - 3.5, seal.y - 3.6), pos2(seal.x - 3.5, seal.y + 3.6)], ink_st));
            shapes.push(Shape::line_segment([pos2(seal.x - 1.0, seal.y - 2.2), pos2(seal.x - 1.0, seal.y + 2.2)], guide_st));
        }
    }

    shapes
}

/// Tactile double-bezel chassis housing inspired by machined audio hardware:
/// outer 4px recessed collar (`16px` radius) + soft elevation shadow + matte/semi-opaque inner deck
/// (`12px` radius) + subtle inner rim highlight + architectural blueprint motifs or grid.
pub fn machined_bezel_frame(
    ui: &mut Ui,
    p: &Palette,
    focused: bool,
    grid_bg: bool,
    margin: Margin,
    add: impl FnOnce(&mut Ui),
) -> Rect {
    let motif = if grid_bg { BlueprintMotif::Dictate } else { BlueprintMotif::None };
    machined_bezel_frame_motif(ui, p, focused, grid_bg, motif, margin, add)
}

pub fn machined_bezel_frame_motif(
    ui: &mut Ui,
    p: &Palette,
    focused: bool,
    grid_bg: bool,
    motif: BlueprintMotif,
    margin: Margin,
    add: impl FnOnce(&mut Ui),
) -> Rect {
    let bg_idx = ui.painter().add(Shape::Noop);
    let outer_w = ui.available_width();
    let pad = 4_i8;
    let total_margin = Margin {
        left: margin.left.saturating_add(pad),
        right: margin.right.saturating_add(pad),
        top: margin.top.saturating_add(pad),
        bottom: margin.bottom.saturating_add(pad),
    };
    let content_w = (outer_w - (total_margin.left + total_margin.right) as f32).max(80.0);
    let inner = Frame::default()
        .inner_margin(total_margin)
        .show(ui, |ui| {
            ui.set_width(content_w);
            ui.set_max_width(content_w);
            add(ui);
        });
    let outer_rect = inner.response.rect;
    let inner_rect = outer_rect.shrink(pad as f32);
    let bezel_rgb = blend(p.bg, p.surface, if p.dark { 0.35 } else { 0.45 });
    let bezel_fill = if p.grid.is_some() {
        Color32::from_rgba_unmultiplied(
            bezel_rgb.r(),
            bezel_rgb.g(),
            bezel_rgb.b(),
            if p.dark { 182 } else { 196 },
        )
    } else {
        bezel_rgb
    };
    let inner_stroke = if focused { p.accent } else { p.line_soft() };
    let shadow_shape = card_shadow(p, 14, 5).as_shape(inner_rect, CornerRadius::same(12));

    let mut shapes = vec![
        Shape::rect_filled(outer_rect, CornerRadius::same(16), bezel_fill),
        Shape::rect_stroke(
            outer_rect,
            CornerRadius::same(16),
            Stroke::new(1.0_f32, p.line_faint()),
            StrokeKind::Inside,
        ),
        Shape::from(shadow_shape),
        Shape::rect_filled(inner_rect, CornerRadius::same(12), p.hero_fill()),
    ];
    if p.grid.is_some() {
        // Avoid double-grid moire against the background grid showing through hero_fill();
        // draw delicate architectural blueprint motifs / artist cookies instead.
        shapes.extend(blueprint_motif_shapes(inner_rect, p, motif));
    } else if grid_bg {
        shapes.extend(drafting_grid_shapes(inner_rect, p));
    }
    shapes.push(Shape::rect_stroke(
        inner_rect.shrink(1.0),
        CornerRadius::same(11),
        Stroke::new(
            1.0_f32,
            Color32::from_white_alpha(if p.dark { 10 } else { 110 }),
        ),
        StrokeKind::Inside,
    ));
    shapes.push(Shape::rect_stroke(
        inner_rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, inner_stroke),
        StrokeKind::Inside,
    ));
    ui.painter().set(bg_idx, Shape::Vec(shapes));
    outer_rect
}

/// Soft-shadow elevated matte/semi-opaque card (`12px` radius) with subtle rounded inner specular highlight.
pub fn elevated_card(
    ui: &mut Ui,
    p: &Palette,
    focused: bool,
    margin: Margin,
    add: impl FnOnce(&mut Ui),
) -> Rect {
    let bg_idx = ui.painter().add(Shape::Noop);
    let outer_w = ui.available_width();
    let content_w = (outer_w - (margin.left + margin.right) as f32).max(80.0);
    let inner = Frame::default()
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(content_w);
            ui.set_max_width(content_w);
            add(ui);
        });
    let rect = inner.response.rect;
    let border = if focused { p.accent } else { p.line_soft() };
    let shadow_shape = card_shadow(p, 14, 5).as_shape(rect, CornerRadius::same(12));
    ui.painter().set(
        bg_idx,
        Shape::Vec(vec![
            Shape::from(shadow_shape),
            Shape::rect_filled(rect, CornerRadius::same(12), p.card_fill()),
            Shape::rect_stroke(
                rect.shrink(1.0),
                CornerRadius::same(11),
                Stroke::new(
                    1.0_f32,
                    Color32::from_white_alpha(if p.dark { 9 } else { 100 }),
                ),
                StrokeKind::Inside,
            ),
            Shape::rect_stroke(
                rect,
                CornerRadius::same(12),
                Stroke::new(1.0_f32, border),
                StrokeKind::Inside,
            ),
        ]),
    );
    rect
}

/// Circular machined hardware record puck (`54×54`) with recessed outer ring, solid core disc,
/// centered mic/stop glyph, and instant keyboard focus ring.
pub fn puck_record_btn(ui: &mut Ui, p: &Palette, recording: bool, enabled: bool) -> Response {
    let size = 54.0_f32;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let painter = ui.painter();
    let c = rect.center();
    let outer_r = size * 0.5 - 1.0;
    let ring_col = if !enabled {
        p.line_faint()
    } else if resp.hovered() || recording {
        p.accent
    } else {
        p.line
    };
    painter.circle(c, outer_r, p.bg, Stroke::new(2.0_f32, ring_col));

    let core_fill = if !enabled {
        p.surface2
    } else if recording {
        p.rec
    } else {
        p.accent
    };
    let core_fg = if !enabled {
        p.faint
    } else if recording {
        Color32::WHITE
    } else {
        p.accent_fg
    };
    let core_r = if resp.is_pointer_button_down_on() && enabled { 18.0 } else { 19.0 };
    painter.circle_filled(c, core_r, core_fill);

    if recording {
        let stop_sq = Rect::from_center_size(c, vec2(12.0, 12.0));
        painter.rect_filled(stop_sq, CornerRadius::same(2), core_fg);
    } else {
        let icon_rect = Rect::from_center_size(c, vec2(18.0, 18.0));
        draw_icon(painter, icon_rect, Icon::Mic, core_fg);
    }

    if resp.has_focus() {
        painter.circle_stroke(c, outer_r + 3.0, Stroke::new(2.0_f32, p.accent));
    }
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Render a disabled `egui::Button` without `egui`'s hardcoded fade-out tint so explicit
/// WCAG-verified disabled tokens preserve >= 4.5:1 contrast while keeping `resp.enabled() == false`
/// (ensuring `.on_disabled_hover_text(...)` works and hover highlights/clicks stay suppressed).
pub fn add_disabled_btn(ui: &mut Ui, btn: egui::Button<'_>) -> Response {
    let mut resp = ui
        .scope(|ui| {
            let noninteractive = ui.visuals().widgets.noninteractive;
            ui.visuals_mut().widgets.hovered = noninteractive;
            ui.visuals_mut().widgets.active = noninteractive;
            ui.add(btn.sense(Sense::hover()))
        })
        .inner;
    resp.flags
        .remove(egui::response::Flags::ENABLED | egui::response::Flags::HOVERED);
    resp
}

fn themed_btn(
    ui: &mut Ui,
    text: RichText,
    fill: Color32,
    stroke: Stroke,
    min_h: f32,
    enabled: bool,
) -> Response {
    let b = egui::Button::new(text)
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .min_size(vec2(0.0, min_h));
    if enabled {
        ui.add(b)
    } else {
        add_disabled_btn(ui, b)
    }
}

pub fn primary_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let (fg, fill, stroke) = if enabled {
        (p.accent_fg, p.accent, Stroke::NONE)
    } else {
        (p.disabled_btn_fg(), p.disabled_btn_fill(), Stroke::new(1.0_f32, p.line_soft()))
    };
    themed_btn(ui, RichText::new(text).size(13.5).strong().color(fg), fill, stroke, 34.0, enabled)
}

pub fn secondary_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let (fg, fill, stroke) = if enabled {
        (p.fg, p.surface, Stroke::new(1.0_f32, p.line))
    } else {
        (p.disabled_btn_fg(), p.disabled_btn_fill(), Stroke::new(1.0_f32, p.line_soft()))
    };
    themed_btn(ui, RichText::new(text).size(13.0).color(fg), fill, stroke, 32.0, enabled)
}

pub fn ghost_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let fg = if enabled { p.muted } else { p.disabled_btn_fg() };
    themed_btn(ui, RichText::new(text).size(13.0).color(fg), Color32::TRANSPARENT, Stroke::NONE, 32.0, enabled)
}

pub fn danger_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let (fg, fill, stroke) = if enabled {
        (p.rec, blend(p.surface, p.rec, 0.16), Stroke::new(1.0_f32, p.rec.gamma_multiply(0.6)))
    } else {
        (p.disabled_btn_fg(), p.disabled_btn_fill(), Stroke::new(1.0_f32, p.line_soft()))
    };
    themed_btn(ui, RichText::new(text).size(13.0).color(fg), fill, stroke, 32.0, enabled)
}

fn badge_colors(p: &Palette, tint: Option<Color32>, hovered: bool) -> (Color32, Color32, Stroke) {
    let base_fg = tint.unwrap_or(p.muted);
    let fill_alpha = if p.dark { 0.16 } else { 0.08 };
    let base_fill = tint.map_or(p.surface2, |c| blend(p.surface, c, fill_alpha));
    let base_stroke = tint.map_or(p.line, |c| blend(p.line, c, 0.45));
    if hovered {
        let fg = if tint.is_none() { p.fg } else { base_fg };
        let fill = blend(base_fill, p.accent, if p.dark { 0.14 } else { 0.10 });
        let stroke = blend(base_stroke, p.accent, 0.85);
        (fg, fill, Stroke::new(1.25_f32, stroke))
    } else {
        (base_fg, base_fill, Stroke::new(1.0_f32, base_stroke))
    }
}

fn badge_inner(
    ui: &mut Ui,
    p: &Palette,
    text: &str,
    tint: Option<Color32>,
    interactive: bool,
) -> Response {
    let font = FontId::new(11.5, FontFamily::Name("semibold".into()));
    let probe_galley = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font.clone(), p.muted));
    let desired = vec2(probe_galley.size().x + 18.0, (probe_galley.size().y + 6.0).max(20.0));
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::hover());
    let hovered = interactive && resp.hovered();
    let (fg, fill, stroke) = badge_colors(p, tint, hovered);
    let galley = if fg == p.muted {
        probe_galley
    } else {
        ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, fg))
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(99), fill);
    painter.rect_stroke(rect, CornerRadius::same(99), stroke, StrokeKind::Inside);
    painter.galley(
        pos2(rect.left() + 9.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    if interactive {
        resp = resp.on_hover_cursor(egui::CursorIcon::Help);
    }
    resp
}

pub fn badge(ui: &mut Ui, p: &Palette, text: &str, tint: Option<Color32>) -> Response {
    badge_inner(ui, p, text, tint, false)
}

/// Pill badge with subtle hover affordance (`CursorIcon::Help` and accent-shifted border)
/// for attaching `.on_hover_ui(...)` explanations without changing resting badge styling.
pub fn hoverable_badge(ui: &mut Ui, p: &Palette, text: &str, tint: Option<Color32>) -> Response {
    badge_inner(ui, p, text, tint, true)
}

/// Fixed width of Draftr's Studio LED Keycap toggle switch (`42 × 20 px` visual housing).
pub const TOGGLE_WIDTH: f32 = 42.0;

fn ui_animations_enabled(ctx: &egui::Context) -> bool {
    let id = Id::new("draftr_ui_animations_enabled");
    if let Some(v) = ctx.data(|d| d.get_temp::<bool>(id)) {
        return v;
    }
    let v = crate::lantern::animations_enabled();
    ctx.data_mut(|d| d.insert_temp(id, v));
    v
}

/// Tactile Studio LED Keycap switch (`42 × 20 px` housing inside a `42 × 24 px` hit target).
pub fn pill_toggle(ui: &mut Ui, p: &Palette, value: &mut bool) -> Response {
    let desired = vec2(TOGGLE_WIDTH, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    let enabled = ui.is_enabled();
    if enabled && resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *value, ""));

    let dur = if ui_animations_enabled(ui.ctx()) { 0.15 } else { 0.0 };
    let t_raw = ui.ctx().animate_bool_with_time(resp.id, *value, dur);
    let t = t_raw * t_raw * (3.0 - 2.0 * t_raw);

    let slot = Rect::from_center_size(rect.center(), vec2(TOGGLE_WIDTH, 20.0));
    let tc = p.toggle_switch_colors();
    let hovered = enabled && resp.hovered();

    // egui's `add_enabled_ui(false, ...)` fades all painted shapes once via `fade_out_to_color()`;
    // keep raw palette tokens here so disabled switches are dimmed once rather than twice.
    let slot_fill = blend(tc.slot_off_fill, tc.slot_on_fill, t);
    let slot_stroke = if hovered {
        p.accent
    } else {
        blend(tc.slot_off_stroke, tc.slot_on_stroke, t)
    };
    let cap_fill = blend(tc.cap_off_fill, tc.cap_on_fill, t);
    let cap_stroke_off = if hovered { tc.slot_off_stroke } else { tc.cap_off_stroke };
    let cap_stroke = blend(cap_stroke_off, tc.cap_on_stroke, t);
    let led_col = blend(tc.led_off, tc.led_on, t);

    let painter = ui.painter();

    // 1. Recessed slot housing + subtle top inner recess shadow + 1px slot border.
    painter.rect_filled(slot, CornerRadius::same(6), slot_fill);
    if enabled {
        let recess_col = Color32::from_black_alpha(if p.dark { 72 } else { 24 });
        painter.line_segment(
            [pos2(slot.left() + 5.0, slot.top() + 1.25), pos2(slot.right() - 5.0, slot.top() + 1.25)],
            Stroke::new(1.0_f32, recess_col),
        );
    }
    painter.rect_stroke(
        slot,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, slot_stroke),
        StrokeKind::Inside,
    );

    // 2. Sliding tactile keycap geometry (concentric 4px radius inside 6px slot with 2px pad).
    let pad = 2.0;
    let cap_w = 20.0;
    let cap_h = 16.0;
    let cap_x = egui::lerp((slot.left() + pad)..=(slot.right() - pad - cap_w), t);
    let cap = Rect::from_min_size(pos2(cap_x, slot.top() + pad), vec2(cap_w, cap_h));

    // 3. Soft keycap drop shadow.
    if enabled {
        painter.rect_filled(
            cap.translate(vec2(0.0, 1.0)),
            CornerRadius::same(4),
            Color32::from_black_alpha(if p.dark { 72 } else { 24 }),
        );
    }

    // 4. Keycap body + border + 1px top specular rim highlight.
    painter.rect_filled(cap, CornerRadius::same(4), cap_fill);
    painter.rect_stroke(
        cap,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, cap_stroke),
        StrokeKind::Inside,
    );
    let spec_alpha = if p.dark { 28 } else { 185 };
    painter.line_segment(
        [pos2(cap.left() + 4.0, cap.top() + 1.0), pos2(cap.right() - 4.0, cap.top() + 1.0)],
        Stroke::new(1.0_f32, Color32::from_white_alpha(spec_alpha)),
    );

    // 5. Status LED halo when active + 6. Crisp center LED pip.
    if enabled && t > 0.05 {
        painter.circle_filled(cap.center(), 4.5, tc.led_halo.gamma_multiply(t));
    }
    painter.circle_filled(cap.center(), 2.3, led_col);

    // 7. Keyboard focus ring.
    if resp.has_focus() {
        painter.rect_stroke(
            slot.expand(2.5),
            CornerRadius::same(8),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }

    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Leading visual ornament rendered inline with a top-border legend title.
#[derive(Clone, Copy)]
pub enum LegendLead<'a> {
    None,
    /// Steady or pulsing status dot (e.g. Meeting notes live state).
    StatusDot { color: Color32, pulse: Option<f32> },
    /// Real Windows app logo (or monogram fallback) inline on the top border.
    AppIcon { app_name: &'a str, icon_b64: Option<&'a str> },
    /// Interactive disclosure triangle for collapsible titled cards.
    Disclosure { open: bool, hovered: bool },
}

/// Optional pill badge rendered inline on the top border next to the legend title.
#[derive(Clone, Copy)]
pub struct LegendBadge<'a> {
    pub text: &'a str,
    pub tint: Option<Color32>,
}

/// Configuration for `frame_titled_ext` — single source of truth for Draftr's
/// `<fieldset><legend>` border-inline card grammar across every page.
pub struct TitledFrame<'a> {
    pub title: &'a str,
    pub lead: LegendLead<'a>,
    pub badges: &'a [LegendBadge<'a>],
    pub focused: bool,
    /// Compact uppercase eyebrow style (e.g. History KPI stat cards: TODAY, THIS WEEK).
    pub compact: bool,
    /// Optional fixed outer width (e.g. multi-column KPI grid). Defaults to `ui.available_width()`.
    pub width: Option<f32>,
    /// Optional custom inner margins.
    pub margin: Option<Margin>,
}

pub(crate) fn layout_clipped_legend(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> std::sync::Arc<egui::Galley> {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if full.size().x <= max_w || text.chars().count() <= 2 {
        return full;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 1usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "…";
        if painter.layout_no_wrap(cand, font.clone(), color).size().x <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let clipped: String = chars[..lo].iter().collect::<String>() + "…";
    painter.layout_no_wrap(clipped, font, color)
}

/// Core border-inline titled card renderer.
/// Seamlessly masks the straight top border (strictly past the `12 px` rounded corners)
/// with `p.bg` above and `p.surface` below. Returns the card `Rect` and legend hit `Rect`.
pub fn frame_titled_ext(
    ui: &mut Ui,
    p: &Palette,
    cfg: &TitledFrame<'_>,
    add: impl FnOnce(&mut Ui),
) -> (Rect, Rect) {
    let (rect, legend_rect, _) = frame_titled_ext_with_badges(ui, p, cfg, &[], add);
    (rect, legend_rect)
}

fn frame_titled_ext_with_badges(
    ui: &mut Ui,
    p: &Palette,
    cfg: &TitledFrame<'_>,
    hovered_badges: &[bool],
    add: impl FnOnce(&mut Ui),
) -> (Rect, Rect, Vec<Rect>) {
    let border = if cfg.focused { p.accent } else { p.line_soft() };
    let margin = cfg.margin.unwrap_or_else(|| {
        if cfg.compact {
            Margin { left: 14, right: 14, top: 14, bottom: 12 }
        } else {
            Margin { left: 16, right: 16, top: 18, bottom: 14 }
        }
    });
    let top_outer: i8 = if cfg.compact { 8 } else { 12 };

    let bg_idx = ui.painter().add(Shape::Noop);
    let outer_w = cfg.width.unwrap_or_else(|| ui.available_width());
    let content_w = (outer_w - (margin.left + margin.right) as f32).max(80.0);
    let inner = Frame::default()
        .outer_margin(Margin { top: top_outer, left: 0, right: 0, bottom: 0 })
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(content_w);
            ui.set_max_width(content_w);
            add(ui);
        });
    // `Frame::show(...).response.rect` includes `outer_margin`; shift `min.y` down by
    // `top_outer` so the border-inline legend sits cleanly inside reserved headroom.
    let mut rect = inner.response.rect;
    rect.min.y += top_outer as f32;
    let shadow_shape = card_shadow(p, 10, 4).as_shape(rect, CornerRadius::same(12));
    let painter = ui.painter();
    painter.set(
        bg_idx,
        Shape::Vec(vec![
            Shape::from(shadow_shape),
            Shape::rect_filled(rect, CornerRadius::same(12), p.card_fill()),
            Shape::rect_stroke(
                rect,
                CornerRadius::same(12),
                Stroke::new(1.0_f32, border),
                StrokeKind::Inside,
            ),
        ]),
    );

    // Keep the seam mask strictly past the 12 px rounded top corners so it never clips the arc.
    let mask_left = rect.left() + 13.0;
    let right_limit = rect.right() - 13.0;
    let pad_x = if cfg.compact { 5.0 } else { 6.0 };
    let mut cursor_x = mask_left + pad_x;

    let (lead_w, min_half_h) = match cfg.lead {
        LegendLead::None => (0.0_f32, 0.0_f32),
        LegendLead::StatusDot { .. } => (16.0_f32, 8.0_f32),
        LegendLead::AppIcon { .. } => (24.0_f32, 10.0_f32),
        LegendLead::Disclosure { .. } => (15.0_f32, 8.0_f32),
    };

    // Pre-lay out top-border badges so long titles reserve room for metadata badges
    // instead of silently dropping duration/source/timestamp pills on narrow widths.
    let badge_font = FontId::new(11.5, FontFamily::Name("semibold".into()));
    let laid_out_badges: Vec<(std::sync::Arc<egui::Galley>, Color32, Color32, Stroke, f32, f32)> =
        cfg.badges
            .iter()
            .filter(|b| !b.text.is_empty())
            .enumerate()
            .map(|(idx, b)| {
                let is_hovered = hovered_badges.get(idx).copied().unwrap_or(false);
                let (fg, fill, stroke) = badge_colors(p, b.tint, is_hovered);
                let bgal = painter.layout_no_wrap(b.text.to_owned(), badge_font.clone(), fg);
                let bw = bgal.size().x + 14.0;
                let bh = (bgal.size().y + 6.0).max(20.0);
                (bgal, fg, fill, stroke, bw, bh)
            })
            .collect();
    let total_badges_w: f32 = if laid_out_badges.is_empty() {
        0.0
    } else {
        4.0 + laid_out_badges.iter().map(|(_, _, _, _, bw, _)| *bw).sum::<f32>()
            + 6.0 * laid_out_badges.len().saturating_sub(1) as f32
    };

    let (title_font, title_col) = if cfg.compact {
        (FontId::new(11.0, FontFamily::Name("semibold".into())), p.muted)
    } else {
        (FontId::new(15.5, FontFamily::Name("humanist".into())), p.fg)
    };
    let full_title_budget = (right_limit - pad_x - (cursor_x + lead_w)).max(24.0);
    let badge_reserve = total_badges_w.min((full_title_budget - 72.0).max(0.0));
    let max_title_w = (full_title_budget - badge_reserve).max(24.0);
    let galley = layout_clipped_legend(painter, cfg.title, title_font, title_col, max_title_w);
    let title_w = galley.size().x;
    let title_h = galley.size().y;

    let mask_right = (cursor_x + lead_w + title_w + pad_x).min(right_limit);
    let mask_w = (mask_right - mask_left).max(0.0);
    let half_h = (title_h * 0.56).max(min_half_h).max(7.0);

    if p.grid.is_some() {
        // Erase only the 1px top border behind the inline title so the background grid stays intact.
        let seam_col = blend(p.bg, p.card_composite_bg(), 0.5);
        let seam_mask = Rect::from_min_size(pos2(mask_left, rect.top() - 0.75), vec2(mask_w, 2.5));
        painter.rect_filled(seam_mask, CornerRadius::ZERO, seam_col);
    } else {
        // Two-tone mask: top half matches page bg, bottom half matches card surface.
        let top_mask = Rect::from_min_size(pos2(mask_left, rect.top() - half_h), vec2(mask_w, half_h));
        let bot_mask = Rect::from_min_size(pos2(mask_left, rect.top()), vec2(mask_w, half_h));
        painter.rect_filled(top_mask, CornerRadius::ZERO, p.bg);
        painter.rect_filled(bot_mask, CornerRadius::ZERO, p.surface);
    }

    // Paint leading ornament on the border line
    match cfg.lead {
        LegendLead::None => {}
        LegendLead::StatusDot { color, pulse } => {
            let center = pos2(cursor_x + 5.0, rect.top());
            if let Some(p_val) = pulse {
                painter.circle_filled(center, 4.5 + p_val * 2.2, color.gamma_multiply(0.28));
            }
            painter.circle_filled(center, 4.0, color);
            cursor_x += lead_w;
        }
        LegendLead::AppIcon { app_name, icon_b64 } => {
            let icon_rect = Rect::from_min_size(pos2(cursor_x, rect.top() - 9.0), vec2(18.0, 18.0));
            paint_app_icon_at(ui, icon_rect, p, app_name, icon_b64);
            cursor_x += lead_w;
        }
        LegendLead::Disclosure { open, hovered } => {
            let cx = cursor_x + 4.5;
            let cy = rect.top();
            let tri_col = if hovered { p.accent } else { p.muted };
            let pts = if open {
                vec![pos2(cx - 4.0, cy - 2.0), pos2(cx + 4.0, cy - 2.0), pos2(cx, cy + 3.0)]
            } else {
                vec![pos2(cx - 2.5, cy - 4.0), pos2(cx + 3.0, cy), pos2(cx - 2.5, cy + 4.0)]
            };
            painter.add(Shape::convex_polygon(pts, tri_col, Stroke::NONE));
            cursor_x += lead_w;
        }
    }

    let tl = pos2(cursor_x, rect.top() - title_h * 0.5);
    painter.galley(tl, galley, title_col);

    // Paint pre-laid-out inline pill badges on the top border
    let mut bx = mask_right + 4.0;
    let mut badge_rects = Vec::with_capacity(laid_out_badges.len());
    for (bgal, fg, fill, stroke, bw, bh) in laid_out_badges {
        if bx + bw > right_limit {
            continue;
        }
        let b_rect = Rect::from_min_size(pos2(bx, rect.top() - bh * 0.5), vec2(bw, bh));
        painter.rect_filled(b_rect, CornerRadius::same(99), fill);
        painter.rect_stroke(b_rect, CornerRadius::same(99), stroke, StrokeKind::Inside);
        painter.galley(
            pos2(b_rect.left() + 7.0, b_rect.center().y - bgal.size().y * 0.5),
            bgal,
            fg,
        );
        badge_rects.push(b_rect);
        bx += bw + 6.0;
    }

    let legend_rect = Rect::from_min_max(
        pos2(mask_left, rect.top() - half_h),
        pos2(mask_right, rect.top() + half_h),
    );
    (rect, legend_rect, badge_rects)
}

/// Bordered card with an inline top-border pill badge that supports click/keyboard
/// pinning as well as hover breakdown tooltips. Preserves the resting badge style while
/// adding focus ring, `>= 28px` vertical hit area, and accessible button semantics.
pub fn frame_titled_interactive_badge(
    ui: &mut Ui,
    p: &Palette,
    id_salt: &str,
    title: &str,
    badge_text: &str,
    badge_tint: Option<Color32>,
    focused: bool,
    add: impl FnOnce(&mut Ui),
) -> Response {
    let badge_id = ui.make_persistent_id(("frame_badge_hover", id_salt));
    let prev_active = ui.ctx().data(|d| d.get_temp::<bool>(badge_id).unwrap_or(false));
    let badges = [LegendBadge { text: badge_text, tint: badge_tint }];
    let cfg = TitledFrame {
        title,
        lead: LegendLead::None,
        badges: &badges,
        focused,
        compact: false,
        width: None,
        margin: None,
    };
    let (card_rect, _legend_rect, badge_rects) =
        frame_titled_ext_with_badges(ui, p, &cfg, &[prev_active], add);
    if let Some(&b_rect) = badge_rects.first() {
        let hit_h = b_rect.height().max(28.0);
        let hit_rect = Rect::from_center_size(b_rect.center(), vec2(b_rect.width() + 4.0, hit_h));
        let resp = ui
            .interact(hit_rect, badge_id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, badge_text)
        });
        if resp.has_focus() {
            ui.painter().rect_stroke(
                b_rect.expand(2.5),
                CornerRadius::same(99),
                Stroke::new(2.0_f32, p.accent),
                StrokeKind::Outside,
            );
        }
        let active = resp.hovered() || resp.has_focus();
        if active != prev_active {
            ui.ctx().request_repaint();
        }
        ui.ctx().data_mut(|d| d.insert_temp(badge_id, active));
        resp
    } else {
        ui.ctx().data_mut(|d| d.insert_temp(badge_id, false));
        ui.interact(Rect::from_min_size(card_rect.right_top(), Vec2::ZERO), badge_id, Sense::hover())
    }
}

/// Bordered card whose title cuts cleanly through the top border like `<fieldset><legend>`.
/// Seamlessly masks the border with `p.bg` above and `p.surface` below.
pub fn frame_titled(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    badge_text: Option<&str>,
    focused: bool,
    add: impl FnOnce(&mut Ui),
) {
    let badge_arr = badge_text.map(|text| [LegendBadge { text, tint: None }]);
    let cfg = TitledFrame {
        title,
        lead: LegendLead::None,
        badges: badge_arr.as_ref().map_or(&[], |a| a.as_slice()),
        focused,
        compact: false,
        width: None,
        margin: None,
    };
    frame_titled_ext(ui, p, &cfg, add);
}

/// Bordered card with an optional tinted badge inline on the top border.
pub fn frame_titled_badge(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    badge_text: &str,
    badge_tint: Option<Color32>,
    focused: bool,
    add: impl FnOnce(&mut Ui),
) {
    let badges = [LegendBadge { text: badge_text, tint: badge_tint }];
    let cfg = TitledFrame {
        title,
        lead: LegendLead::None,
        badges: &badges,
        focused,
        compact: false,
        width: None,
        margin: None,
    };
    frame_titled_ext(ui, p, &cfg, add);
}

/// Collapsible border-inline titled card whose top-border legend toggles open/closed.
/// Returns `true` when the top-border legend itself was clicked.
pub fn frame_titled_disclosure(
    ui: &mut Ui,
    p: &Palette,
    id_salt: &str,
    title: &str,
    badge_text: Option<&str>,
    open: &mut bool,
    add: impl FnOnce(&mut Ui, bool),
) -> bool {
    let toggle_id = ui.make_persistent_id(("frame_disclosure", id_salt));
    let prev_hovered = ui.ctx().data(|d| d.get_temp::<bool>(toggle_id).unwrap_or(false));
    let badge_arr = badge_text.map(|text| [LegendBadge { text, tint: None }]);
    let is_open = *open;
    let margin = if is_open {
        Margin { left: 16, right: 16, top: 18, bottom: 14 }
    } else {
        Margin { left: 16, right: 16, top: 16, bottom: 11 }
    };
    let cfg = TitledFrame {
        title,
        lead: LegendLead::Disclosure { open: is_open, hovered: prev_hovered },
        badges: badge_arr.as_ref().map_or(&[], |a| a.as_slice()),
        focused: false,
        compact: false,
        width: None,
        margin: Some(margin),
    };
    let (_card_rect, legend_rect) = frame_titled_ext(ui, p, &cfg, |ui| add(ui, is_open));
    let hit = legend_rect.expand2(vec2(4.0, 2.0));
    let resp = ui
        .interact(hit, toggle_id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if is_open { "Collapse section" } else { "Expand section" });
    let hovered = resp.hovered();
    if hovered != prev_hovered {
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(toggle_id, hovered));
    if resp.clicked() {
        *open = !*open;
        return true;
    }
    false
}

/// Interactive Dictation Hotkey card with **"Hotkey" centered inline with the top border**
/// and individual rounded keycap pills inside (e.g. `[Ctrl] + [→]` or `[Right Ctrl]`).
#[allow(dead_code)]
pub fn hotkey_card(ui: &mut Ui, p: &Palette, parts: &[String], active: bool) -> Response {
    let display_parts: Vec<&str> = if parts.is_empty() {
        vec!["Right Ctrl"]
    } else {
        parts.iter().map(String::as_str).collect()
    };

    // Measure keycaps width so card hugs content cleanly
    let key_font = FontId::new(16.0, FontFamily::Proportional);
    let plus_font = FontId::proportional(13.0);
    let mut inner_w = 0.0_f32;
    let mut cap_widths = Vec::with_capacity(display_parts.len());
    for (idx, part) in display_parts.iter().enumerate() {
        let tw = ui.fonts(|f| f.layout_no_wrap((*part).to_owned(), key_font.clone(), p.fg).size().x);
        let cw = (tw + 18.0).max(38.0);
        cap_widths.push(cw);
        inner_w += cw;
        if idx + 1 < display_parts.len() {
            inner_w += 20.0; // space for '+'
        }
    }
    let card_w = (inner_w + 28.0).clamp(112.0, 240.0);
    let card_h = 68.0;

    let (outer, resp) = ui.allocate_exact_size(vec2(card_w, card_h + 7.0), Sense::click());
    let rect = Rect::from_min_size(pos2(outer.left(), outer.top() + 7.0), vec2(card_w, card_h));
    let fill = if resp.hovered() { p.surface2 } else { p.surface };
    let border = if active || resp.hovered() { p.accent } else { p.line };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), fill);
    painter.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0_f32, border), StrokeKind::Inside);

    // Centered border-inline "Hotkey" label with two-tone seamless seam mask
    let title_font = FontId::proportional(12.0);
    let title_col = if resp.hovered() { p.fg } else { p.muted };
    let title_gal = painter.layout_no_wrap("Hotkey".into(), title_font, title_col);
    let tw = title_gal.size().x;
    let th = title_gal.size().y;
    let cx = rect.center().x;
    let mask_rect_top = Rect::from_min_size(pos2(cx - tw * 0.5 - 7.0, rect.top() - th * 0.55), vec2(tw + 14.0, th * 0.55));
    let mask_rect_bot = Rect::from_min_size(pos2(cx - tw * 0.5 - 7.0, rect.top()), vec2(tw + 14.0, th * 0.55));
    painter.rect_filled(mask_rect_top, CornerRadius::ZERO, p.bg);
    painter.rect_filled(mask_rect_bot, CornerRadius::ZERO, fill);
    painter.galley(pos2(cx - tw * 0.5, rect.top() - th * 0.5), title_gal, title_col);

    // Draw centered keycaps
    let mut x = rect.center().x - inner_w * 0.5;
    let cy = rect.center().y + 3.0;
    let cap_h = 34.0;
    for (idx, part) in display_parts.iter().enumerate() {
        let cw = cap_widths[idx];
        let cap = Rect::from_min_size(pos2(x, cy - cap_h * 0.5), vec2(cw, cap_h));
        painter.rect_filled(cap, CornerRadius::same(7), p.bg);
        painter.rect_stroke(cap, CornerRadius::same(7), Stroke::new(1.0_f32, p.line), StrokeKind::Inside);
        // Subtle tactile bottom keycap edge
        painter.line_segment(
            [pos2(cap.left() + 4.0, cap.bottom() - 1.0), pos2(cap.right() - 4.0, cap.bottom() - 1.0)],
            Stroke::new(2.0_f32, p.line),
        );
        painter.text(cap.center(), Align2::CENTER_CENTER, *part, key_font.clone(), p.fg);
        x += cw;
        if idx + 1 < display_parts.len() {
            painter.text(pos2(x + 10.0, cy), Align2::CENTER_CENTER, "+", plus_font.clone(), p.muted);
            x += 20.0;
        }
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Click to change dictation hotkey")
}

/// Animated 5-bar waveform instrument (idle dots -> live bars while listening).
pub fn quiet_instrument(ui: &mut Ui, p: &Palette, recording: bool, t: f64) {
    let (r, _) = ui.allocate_exact_size(vec2(30.0, 26.0), Sense::hover());
    let painter = ui.painter();
    let heights = [0.45_f32, 0.85, 1.0, 0.72, 0.4];
    for (i, &base) in heights.iter().enumerate() {
        let x = r.left() + 3.0 + (i as f32) * 6.0;
        if recording {
            let wave = ((t * 5.2 + i as f64 * 0.9).sin() as f32 * 0.35 + 0.65).clamp(0.25, 1.0);
            let h = (20.0 * base * wave).max(4.0);
            let rr = Rect::from_center_size(pos2(x, r.center().y), vec2(3.5, h));
            painter.rect_filled(rr, CornerRadius::same(2), p.accent);
        } else {
            painter.circle_filled(pos2(x, r.center().y), 2.0, p.faint);
        }
    }
}

/// Live audio meter bars on the right side of the Dictate hero.
pub fn hero_bars(ui: &mut Ui, p: &Palette, levels: &VecDeque<f32>, active: bool, t: f64) {
    let n = 16;
    let (r, _) = ui.allocate_exact_size(vec2(n as f32 * 5.0, 24.0), Sense::hover());
    if !active {
        return;
    }
    let painter = ui.painter();
    for i in 0..n {
        let lvl = levels.get(levels.len().saturating_sub(n) + i).copied().unwrap_or(0.0);
        let fallback = ((t * 4.5 + i as f64 * 0.55).sin() as f32 * 0.25 + 0.35).clamp(0.15, 0.7);
        let v = lvl.max(fallback * 0.5).clamp(0.12, 1.0);
        let h = (v * 22.0).max(4.0);
        let bar = Rect::from_center_size(pos2(r.left() + i as f32 * 5.0 + 2.0, r.center().y), vec2(2.6, h));
        painter.rect_filled(bar, CornerRadius::same(1), p.accent.gamma_multiply(0.8));
    }
}

/// Compact bold 3-band color swatch tile for the Appearance theme grid.
pub fn theme_tile_3band(ui: &mut Ui, cur: &Palette, theme: ThemeId, selected: bool, width: f32) -> Response {
    let pal = theme.palette();
    let h = 64.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    let painter = ui.painter();
    let fill = if selected {
        blend(cur.surface, cur.accent, 0.14)
    } else if resp.hovered() {
        cur.surface2
    } else {
        cur.bg
    };
    let border = if selected {
        Stroke::new(1.8_f32, cur.accent)
    } else if resp.hovered() {
        Stroke::new(1.0_f32, cur.accent.gamma_multiply(0.7))
    } else {
        Stroke::new(1.0_f32, cur.line_soft())
    };
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    painter.rect_stroke(rect, CornerRadius::same(10), border, StrokeKind::Inside);

    // 3 bold horizontal swatch segments (bg, accent, fg)
    let pad = 8.0;
    let gap = 4.0;
    let sw_w = ((width - pad * 2.0 - gap * 2.0) / 3.0).max(12.0);
    let sw_h = 24.0;
    for (i, col) in [pal.bg, pal.accent, pal.fg].iter().enumerate() {
        let sx = rect.left() + pad + i as f32 * (sw_w + gap);
        let sr = Rect::from_min_size(pos2(sx, rect.top() + pad), vec2(sw_w, sw_h));
        painter.rect_filled(sr, CornerRadius::same(5), *col);
        if i == 0 {
            if let Some((base, _, _)) = theme.grid_style() {
                let grid_col = blend(pal.bg, base, if pal.dark { 0.16 } else { 0.18 });
                let gst = Stroke::new(1.0_f32, grid_col);
                let step = 8.0_f32;
                let mut gx = sr.left() + step;
                while gx < sr.right() - 2.0 {
                    painter.line_segment([pos2(gx, sr.top() + 2.0), pos2(gx, sr.bottom() - 2.0)], gst);
                    gx += step;
                }
                let mut gy = sr.top() + step;
                while gy < sr.bottom() - 2.0 {
                    painter.line_segment([pos2(sr.left() + 2.0, gy), pos2(sr.right() - 2.0, gy)], gst);
                    gy += step;
                }
            }
        }
        painter.rect_stroke(sr, CornerRadius::same(5), Stroke::new(1.0_f32, cur.line_soft()), StrokeKind::Inside);
    }

    let lbl_col = if selected { cur.fg } else { cur.muted };
    painter.with_clip_rect(rect.shrink2(vec2(pad * 0.75, 2.0))).text(
        pos2(rect.left() + pad, rect.bottom() - 14.0),
        Align2::LEFT_CENTER,
        theme.label(),
        FontId::proportional(11.5),
        lbl_col,
    );
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.5),
            CornerRadius::same(12),
            Stroke::new(2.0_f32, cur.accent),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Miniature layout schematic thumbnail tile (`Writer's desk`, `Sidebar`, `Compact`).
pub fn layout_tile(ui: &mut Ui, p: &Palette, layout: LayoutId, selected: bool, width: f32) -> Response {
    let h = 112.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    let painter = ui.painter();
    let fill = if selected { blend(p.surface, p.accent, 0.12) } else if resp.hovered() { p.surface2 } else { p.bg };
    let border = if selected { Stroke::new(1.8_f32, p.accent) } else { Stroke::new(1.0_f32, p.line_soft()) };
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    painter.rect_stroke(rect, CornerRadius::same(10), border, StrokeKind::Inside);

    // Miniature window schematic
    let preview = Rect::from_min_size(pos2(rect.left() + 12.0, rect.top() + 10.0), vec2(width - 24.0, 52.0));
    painter.rect_filled(preview, CornerRadius::same(6), p.bg);
    painter.rect_stroke(preview, CornerRadius::same(6), Stroke::new(1.0_f32, p.line_soft()), StrokeKind::Inside);

    match layout {
        LayoutId::Desk => {
            painter.rect_filled(Rect::from_min_size(pos2(preview.left() + 6.0, preview.top() + 6.0), vec2(18.0, 5.0)), CornerRadius::same(2), p.accent);
            for i in 0..3 {
                painter.rect_filled(Rect::from_min_size(pos2(preview.left() + 28.0 + i as f32 * 15.0, preview.top() + 6.0), vec2(11.0, 4.0)), CornerRadius::same(2), p.surface2);
            }
            painter.rect_filled(Rect::from_min_size(pos2(preview.left() + 8.0, preview.top() + 18.0), vec2(preview.width() - 16.0, 12.0)), CornerRadius::same(3), p.surface);
            painter.rect_filled(Rect::from_min_size(pos2(preview.left() + 8.0, preview.top() + 34.0), vec2(preview.width() - 16.0, 10.0)), CornerRadius::same(3), p.surface);
        }
        LayoutId::Sidebar => {
            let rail = Rect::from_min_size(pos2(preview.left() + 4.0, preview.top() + 4.0), vec2(24.0, preview.height() - 8.0));
            painter.rect_filled(rail, CornerRadius::same(4), p.surface);
            painter.rect_filled(Rect::from_min_size(pos2(rail.left() + 4.0, rail.top() + 5.0), vec2(16.0, 5.0)), CornerRadius::same(2), p.accent);
            painter.rect_filled(Rect::from_min_size(pos2(rail.left() + 4.0, rail.top() + 14.0), vec2(14.0, 4.0)), CornerRadius::same(2), p.surface2);
            painter.rect_filled(Rect::from_min_size(pos2(preview.left() + 34.0, preview.top() + 10.0), vec2(preview.width() - 42.0, 16.0)), CornerRadius::same(3), p.surface);
            painter.rect_filled(Rect::from_min_size(pos2(preview.left() + 34.0, preview.top() + 30.0), vec2(preview.width() - 42.0, 14.0)), CornerRadius::same(3), p.surface);
        }
        LayoutId::Compact => {
            let col = Rect::from_center_size(preview.center(), vec2(44.0, preview.height() - 8.0));
            painter.rect_filled(col, CornerRadius::same(4), p.surface);
            painter.rect_filled(Rect::from_min_size(pos2(col.left() + 5.0, col.top() + 5.0), vec2(14.0, 4.0)), CornerRadius::same(2), p.accent);
            painter.rect_filled(Rect::from_min_size(pos2(col.left() + 5.0, col.top() + 14.0), vec2(34.0, 11.0)), CornerRadius::same(2), p.surface2);
            painter.rect_filled(Rect::from_min_size(pos2(col.left() + 5.0, col.top() + 28.0), vec2(34.0, 10.0)), CornerRadius::same(2), p.surface2);
        }
    }

    painter.text(
        pos2(rect.left() + 12.0, rect.bottom() - 32.0),
        Align2::LEFT_CENTER,
        layout.label(),
        FontId::proportional(13.0),
        p.fg,
    );
    painter.text(
        pos2(rect.left() + 12.0, rect.bottom() - 15.0),
        Align2::LEFT_CENTER,
        layout.blurb(),
        FontId::proportional(11.0),
        p.muted,
    );
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.5),
            CornerRadius::same(12),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Miniature histogram + trend sparkline rendered natively via `egui::Painter` with hover tooltip.
pub fn sparkline(ui: &mut Ui, p: &Palette, values: &[Option<f64>], size: Vec2) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let baseline_y = rect.bottom() - 2.0;
    painter.line_segment(
        [pos2(rect.left() + 2.0, baseline_y), pos2(rect.right() - 2.0, baseline_y)],
        Stroke::new(1.0_f32, p.line_faint()),
    );

    let nums: Vec<(usize, f64)> = values.iter().enumerate().filter_map(|(i, v)| v.map(|x| (i, x))).collect();
    if nums.is_empty() {
        return;
    }

    let min_v = nums.iter().map(|(_, v)| *v).fold(f64::INFINITY, f64::min);
    let max_v = nums.iter().map(|(_, v)| *v).fold(f64::NEG_INFINITY, f64::max);
    let flat = (max_v - min_v).abs() < 1e-6;
    let span = (max_v - min_v).max(1e-6);
    let bar_w = if values.len() > 5 { 5.0_f32 } else { 8.0_f32 };
    let x_pad = (bar_w * 0.5 + 3.0).max(5.0);
    let avail_x = (rect.width() - x_pad * 2.0).max(1.0);
    let chart_h = (baseline_y - (rect.top() + 3.0)).max(8.0);
    let n = (values.len().saturating_sub(1)).max(1) as f32;

    let pts: Vec<Pos2> = nums
        .iter()
        .map(|(i, v)| {
            let x = if values.len() <= 1 {
                rect.center().x
            } else {
                rect.left() + x_pad + (*i as f32 / n) * avail_x
            };
            let norm = if flat {
                if *v > 0.0 { 0.55 } else { 0.08 }
            } else {
                (0.12 + 0.88 * ((*v - min_v) / span)) as f32
            };
            let y = baseline_y - norm * chart_h;
            pos2(x, y)
        })
        .collect();

    for (idx, &pt) in pts.iter().enumerate() {
        let is_last = idx + 1 == pts.len();
        let bar_rect = Rect::from_min_max(
            pos2(pt.x - bar_w * 0.5, pt.y),
            pos2(pt.x + bar_w * 0.5, baseline_y),
        );
        if bar_rect.height() >= 1.0 {
            painter.rect_filled(
                bar_rect,
                CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 },
                p.accent.gamma_multiply(if is_last { 0.28 } else { 0.14 }),
            );
        }
    }

    if pts.len() >= 2 {
        painter.add(Shape::line(pts.clone(), Stroke::new(1.6_f32, p.accent)));
    }
    for (idx, &pt) in pts.iter().enumerate() {
        let is_last = idx + 1 == pts.len();
        painter.circle_filled(
            pt,
            if is_last { 2.6 } else { 1.8 },
            p.accent.gamma_multiply(if is_last { 1.0 } else { 0.72 }),
        );
    }

    if resp.hovered() {
        let labels: &[&str] = if values.len() == 7 {
            &["6d ago", "5d ago", "4d ago", "3d ago", "2d ago", "Yesterday", "Today"]
        } else {
            &["3 wks ago", "2 wks ago", "Last wk", "This wk"]
        };
        let summary: Vec<String> = nums
            .iter()
            .map(|(i, v)| {
                let lbl = labels.get(*i).copied().unwrap_or("Period");
                if (*v - v.round()).abs() < 0.05 {
                    format!("{lbl}: {:.0}", v)
                } else {
                    format!("{lbl}: {:.1}", v)
                }
            })
            .collect();
        resp.on_hover_text(summary.join("  ·  "));
    }
}

/// Crisp GPU-painted disclosure triangle + label (never falls back to a missing Unicode glyph box).
pub fn disclosure_btn(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    open: bool,
    size: f32,
    strong: bool,
    color: Color32,
) -> Response {
    let font = if strong {
        FontId::new(size, FontFamily::Name("semibold".into()))
    } else {
        FontId::proportional(size)
    };
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, color));
    let total_w = 16.0 + galley.size().x + 4.0;
    let total_h = galley.size().y.max(22.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::click());
    let painter = ui.painter();
    let cx = rect.left() + 6.0;
    let cy = rect.center().y;
    let tri_color = if resp.hovered() { p.accent } else { color };
    let pts = if open {
        vec![pos2(cx - 4.0, cy - 2.0), pos2(cx + 4.0, cy - 2.0), pos2(cx, cy + 3.0)]
    } else {
        vec![pos2(cx - 2.5, cy - 4.0), pos2(cx + 3.0, cy), pos2(cx - 2.5, cy + 4.0)]
    };
    painter.add(Shape::convex_polygon(pts, tri_color, Stroke::NONE));
    painter.galley(pos2(rect.left() + 16.0, rect.center().y - galley.size().y * 0.5), galley, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Collect the sharpest available base64 PNG icon per lowercased app name.
pub fn build_app_icon_map(history: &[crate::storage::HistoryEntry]) -> HashMap<String, &str> {
    let mut map: HashMap<String, &str> = HashMap::new();
    for entry in history {
        let name = entry.app_name.trim();
        let Some(icon) = entry.app_icon.as_deref().filter(|s| !s.is_empty()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let key = name.to_ascii_lowercase();
        let is_sharp = icon.starts_with("iVBORw0KGgoAAAANSUhEUgAAAIAAAACA");
        match map.get(&key) {
            None => {
                map.insert(key, icon);
            }
            Some(prev) => {
                let prev_sharp = prev.starts_with("iVBORw0KGgoAAAANSUhEUgAAAIAAAACA");
                if is_sharp && !prev_sharp {
                    map.insert(key, icon);
                }
            }
        }
    }
    map
}

fn decode_app_icon_texture(ctx: &egui::Context, icon_b64: &str) -> Option<TextureHandle> {
    if icon_b64.is_empty() || icon_b64.len() > 36_000 || !icon_b64.starts_with("iVBORw0KGgo") {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    icon_b64.hash(&mut hasher);
    let hash = hasher.finish();
    let cache_id = Id::new(("draftr_app_icon_tex", hash));

    if let Some(cached) = ctx.data(|d| d.get_temp::<Option<TextureHandle>>(cache_id)) {
        return cached;
    }

    let decoded = base64::engine::general_purpose::STANDARD
        .decode(icon_b64.trim())
        .ok()
        .and_then(|bytes| image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok())
        .map(|img| {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let ci = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
            ctx.load_texture(format!("app_icon_{hash:x}"), ci, TextureOptions::LINEAR)
        });

    ctx.data_mut(|d| d.insert_temp(cache_id, decoded.clone()));
    decoded
}

/// Paint a real Windows app logo PNG (cached on GPU) or rounded monogram fallback at `rect`.
pub fn paint_app_icon_at(
    ui: &Ui,
    rect: Rect,
    p: &Palette,
    app_name: &str,
    icon_b64: Option<&str>,
) {
    let size = rect.width().min(rect.height());
    let rad = (size * 0.22).round() as u8;
    if let Some(tex) = icon_b64.and_then(|b64| decode_app_icon_texture(ui.ctx(), b64)) {
        egui::Image::from_texture((tex.id(), rect.size()))
            .corner_radius(CornerRadius::same(rad))
            .paint_at(ui, rect);
        return;
    }

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(rad), p.surface2);
    painter.rect_stroke(
        rect,
        CornerRadius::same(rad),
        Stroke::new(1.0_f32, p.line),
        StrokeKind::Inside,
    );
    let initial = app_name
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        initial,
        FontId::new((size * 0.52).max(10.0), FontFamily::Name("semibold".into())),
        p.accent,
    );
}

/// Render a real Windows app logo PNG (cached on GPU) or a crisp rounded monogram fallback.
/// Never renders a bordered text chip/pill — matching Draftr's `.history-app` logo style.
pub fn app_icon(
    ui: &mut Ui,
    p: &Palette,
    app_name: &str,
    icon_b64: Option<&str>,
    size: f32,
) -> Response {
    let tip = if app_name.trim().is_empty() {
        "App not recorded"
    } else {
        app_name.trim()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_app_icon_at(ui, rect, p, app_name, icon_b64);
    resp.on_hover_text(tip)
}

/// Consistent unified dropdown combo box helper matching all Settings selects.
pub fn styled_combo<T: PartialEq + Copy>(
    ui: &mut Ui,
    id: &str,
    current: &mut T,
    selected_text: &str,
    width: f32,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(selected_text)
        .show_ui(ui, |ui| {
            for &(val, label) in options {
                if ui.selectable_value(current, val, label).changed() {
                    changed = true;
                }
            }
        });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeId;

    fn run_toggle_frame(
        ctx: &egui::Context,
        p: &Palette,
        enabled: bool,
        value: &mut bool,
        events: Vec<egui::Event>,
        time: f64,
    ) -> (Rect, bool, egui::FullOutput) {
        let mut rect = Rect::NOTHING;
        let mut changed = false;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add_enabled_ui(enabled, |ui| {
                        let resp = pill_toggle(ui, p, value);
                        rect = resp.rect;
                        changed = resp.changed();
                    });
                });
            },
        );
        (rect, changed, out)
    }

    fn find_rects_of_size(shape: &Shape, target_w: f32, target_h: f32, out: &mut Vec<Rect>) {
        match shape {
            Shape::Rect(r) => {
                if (r.rect.width() - target_w).abs() < 0.5 && (r.rect.height() - target_h).abs() < 0.5 {
                    out.push(r.rect);
                }
            }
            Shape::Vec(items) => {
                for item in items {
                    find_rects_of_size(item, target_w, target_h, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn pill_toggle_allocates_42x24_and_toggles_when_enabled() {
        let ctx = egui::Context::default();
        let p = ThemeId::ClassicBlueprint.palette();
        let mut value = false;

        let (rect, changed, _) = run_toggle_frame(&ctx, &p, true, &mut value, Vec::new(), 0.0);
        assert!((rect.width() - TOGGLE_WIDTH).abs() < 0.5);
        assert!((rect.height() - 24.0).abs() < 0.5);
        assert!(!changed);
        assert!(!value);

        let center = rect.center();
        for (idx, events) in [
            vec![egui::Event::PointerMoved(center)],
            vec![
                egui::Event::PointerMoved(center),
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![
                egui::Event::PointerMoved(center),
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ]
        .into_iter()
        .enumerate()
        {
            let (_, ch, _) = run_toggle_frame(&ctx, &p, true, &mut value, events, (idx + 1) as f64 * 0.05);
            if idx == 2 {
                assert!(ch, "releasing pointer on enabled pill_toggle must mark changed");
            }
        }
        assert!(value, "enabled pill_toggle click must flip false -> true");
    }

    #[test]
    fn pill_toggle_ignores_clicks_when_disabled() {
        let ctx = egui::Context::default();
        let p = ThemeId::ClassicBlueprint.palette();
        let mut value = true;

        let (rect, _, _) = run_toggle_frame(&ctx, &p, false, &mut value, Vec::new(), 0.0);
        let center = rect.center();
        for (idx, events) in [
            vec![egui::Event::PointerMoved(center)],
            vec![
                egui::Event::PointerMoved(center),
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![
                egui::Event::PointerMoved(center),
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ]
        .into_iter()
        .enumerate()
        {
            let (_, ch, _) = run_toggle_frame(&ctx, &p, false, &mut value, events, (idx + 1) as f64 * 0.05);
            assert!(!ch, "disabled pill_toggle must never report changed");
        }
        assert!(value, "disabled pill_toggle must keep original value");
    }

    #[test]
    fn pill_toggle_snaps_immediately_when_reduced_motion_enabled() {
        let ctx = egui::Context::default();
        ctx.data_mut(|d| d.insert_temp(Id::new("draftr_ui_animations_enabled"), false));
        let p = ThemeId::ClassicBlueprint.palette();
        let mut value = false;

        let (rect, _, _) = run_toggle_frame(&ctx, &p, true, &mut value, Vec::new(), 0.0);
        value = true;
        let (_, _, out) = run_toggle_frame(&ctx, &p, true, &mut value, Vec::new(), 0.01);

        let mut cap_rects = Vec::new();
        for clipped in &out.shapes {
            find_rects_of_size(&clipped.shape, 20.0, 16.0, &mut cap_rects);
        }
        assert!(
            !cap_rects.is_empty(),
            "expected 20x16 keycap rect to be painted"
        );
        let slot = Rect::from_center_size(rect.center(), vec2(TOGGLE_WIDTH, 20.0));
        let expected_on_x = slot.right() - 2.0 - 20.0;
        assert!(
            cap_rects.iter().any(|r| (r.min.x - expected_on_x).abs() < 0.5),
            "reduced-motion toggle must snap keycap to On x={expected_on_x:.1} in one frame, got {cap_rects:?}"
        );
    }

    #[test]
    fn pill_toggle_focus_ring_and_space_key_activation_work() {
        let ctx = egui::Context::default();
        let p = ThemeId::ClassicBlueprint.palette();
        let mut value = false;

        let mut focus_id = Id::NULL;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0))),
                time: Some(0.0),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let resp = pill_toggle(ui, &p, &mut value);
                    focus_id = resp.id;
                    resp.request_focus();
                });
            },
        );

        let mut changed = false;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0))),
                time: Some(0.05),
                events: vec![egui::Event::Key {
                    key: egui::Key::Space,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let resp = pill_toggle(ui, &p, &mut value);
                    assert_eq!(resp.id, focus_id);
                    changed = resp.changed();
                });
            },
        );
        assert!(changed && value, "Space key on focused pill_toggle must flip false -> true");

        let mut focus_rings = Vec::new();
        for clipped in &out.shapes {
            find_rects_of_size(&clipped.shape, TOGGLE_WIDTH + 5.0, 25.0, &mut focus_rings);
        }
        assert!(!focus_rings.is_empty(), "focused pill_toggle must paint a 47x25 outer focus ring");
    }

    #[test]
    fn all_painter_icons_and_info_banner_card_render_cleanly() {
        let ctx = egui::Context::default();
        let p = ThemeId::ClassicBlueprint.palette();
        let all_icons = [
            Icon::Mic,
            Icon::Lab,
            Icon::Meetings,
            Icon::History,
            Icon::Settings,
            Icon::Power,
            Icon::Search,
            Icon::Scratchpad,
            Icon::Tasks,
            Icon::Insights,
            Icon::Transforms,
            Icon::Dictionary,
            Icon::Style,
            Icon::Help,
            Icon::CollapseLeft,
            Icon::CollapseRight,
            Icon::Folder,
            Icon::Sparkle,
            Icon::Check,
            Icon::ChevronDown,
            Icon::More,
            Icon::Star,
            Icon::Pin,
            Icon::Play,
            Icon::Copy,
            Icon::Plug,
        ];
        let mut cta_hits = 0usize;
        let mut dismiss_hits = 0usize;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 240.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for icon in all_icons {
                            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            draw_icon(ui.painter(), r, icon, p.fg);
                        }
                    });
                    info_banner_card(
                        ui,
                        &p,
                        "test_tip",
                        "Quiet Mode late at night",
                        "Whisper softly and still get crisp local transcripts.",
                        "Show me",
                        || cta_hits += 1,
                        || dismiss_hits += 1,
                    );
                });
            },
        );
        assert!(!out.shapes.is_empty());
        assert_eq!(cta_hits, 0);
        assert_eq!(dismiss_hits, 0);
    }

    #[test]
    fn disabled_buttons_never_trigger_click_and_info_banner_top_aligns() {
        let ctx = egui::Context::default();
        let p = ThemeId::ClassicBlueprint.palette();

        let draw_row = |ui: &mut Ui| {
            ui.horizontal(|ui| {
                [
                    primary_btn(ui, &p, "Primary", false)
                        .on_hover_text("Enabled tip")
                        .on_disabled_hover_text("Disabled tip"),
                    secondary_btn(ui, &p, "Secondary", false)
                        .on_hover_text("Enabled tip")
                        .on_disabled_hover_text("Disabled tip"),
                    ghost_btn(ui, &p, "Ghost", false)
                        .on_hover_text("Enabled tip")
                        .on_disabled_hover_text("Disabled tip"),
                    danger_btn(ui, &p, "Danger", false)
                        .on_hover_text("Enabled tip")
                        .on_disabled_hover_text("Disabled tip"),
                ]
            })
            .inner
        };

        // 1. Disabled primary/secondary/ghost/danger buttons must not click when pressed & released.
        let mut rects = Vec::new();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520.0, 200.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    rects.extend(draw_row(ui).into_iter().map(|r| r.rect));
                });
            },
        );
        assert_eq!(rects.len(), 4);

        fn collect_tips(s: &Shape, out: &mut Vec<String>) {
            match s {
                Shape::Text(t) => out.push(t.galley.text().to_owned()),
                Shape::Vec(v) => v.iter().for_each(|x| collect_tips(x, out)),
                _ => {}
            }
        }
        // Run a two-frame stationary hover pass per button in an isolated Context (no open
        // tooltip carryover or post-click suppression) so egui's still-pointer check triggers
        // `on_disabled_hover_text`.
        for (idx, rect) in rects.iter().enumerate() {
            let hover_ctx = egui::Context::default();
            hover_ctx.style_mut(|s| s.interaction.tooltip_delay = 0.0);
            let center = rect.center();
            let render_btns = |t: f64, events: Vec<egui::Event>| {
                hover_ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520.0, 200.0))),
                        time: Some(t),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let _ = draw_row(ui);
                        });
                    },
                )
            };
            let _ = render_btns(2.0, vec![egui::Event::PointerMoved(center)]);
            let hover_out = render_btns(2.6, vec![]);
            let mut tips = Vec::new();
            hover_out.shapes.iter().for_each(|c| collect_tips(&c.shape, &mut tips));
            let joined = tips.join("\n");
            assert!(
                joined.contains("Disabled tip"),
                "Hovering disabled button {idx} must show on_disabled_hover_text, got:\n{joined}"
            );
            assert!(
                !joined.contains("Enabled tip"),
                "Hovering disabled button {idx} must NOT show enabled on_hover_text, got:\n{joined}"
            );
        }

        for rect in rects {
            let center = rect.center();
            for pressed in [true, false] {
                let mut clicked = false;
                let mut any_enabled = false;
                let mut any_hovered = false;
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520.0, 200.0))),
                        events: vec![
                            egui::Event::PointerMoved(center),
                            egui::Event::PointerButton {
                                pos: center,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            for r in draw_row(ui) {
                                clicked |= r.clicked();
                                any_enabled |= r.enabled();
                                any_hovered |= r.hovered();
                            }
                        });
                    },
                );
                assert!(!clicked, "Disabled button must never emit clicked() at {center:?}");
                assert!(!any_enabled, "Disabled button must report enabled() == false");
                assert!(!any_hovered, "Disabled button must report hovered() == false");
            }
        }

        // 2. info_banner_card title top y must align within <= 4 px of the leading icon top y.
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(620.0, 180.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    info_banner_card(
                        ui,
                        &p,
                        "align_check",
                        "Working around other people?",
                        "Calibrate Quiet Mode and your mic in 30 seconds.",
                        "Show me how",
                        || {},
                        || {},
                    );
                });
            },
        );

        let mut icon_tops = Vec::new();
        let mut title_top: Option<f32> = None;
        for clipped in &out.shapes {
            match &clipped.shape {
                Shape::Rect(r)
                    if (r.rect.width() - 26.0).abs() < 0.5 && (r.rect.height() - 26.0).abs() < 0.5 =>
                {
                    icon_tops.push(r.rect.top());
                }
                Shape::Text(t) if t.galley.text().contains("Working around other people?") => {
                    title_top = Some(t.pos.y);
                }
                _ => {}
            }
        }
        let icon_top = icon_tops.first().copied().expect("leading 26x26 sparkle tile");
        let title_y = title_top.expect("banner title text shape");
        assert!(
            (title_y - icon_top).abs() <= 4.0,
            "info_banner_card title y ({title_y}) drifted from icon top ({icon_top})"
        );
    }
}
