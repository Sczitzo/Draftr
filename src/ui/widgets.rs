//! Shared pure-Rust egui design system widgets for Draftr.
//!
//! Matches Draftr's visual grammar across all WCAG AA themes:
//! - Rounded bordered cards (`12 px` radius)
//! - Border-inline legend frames (`frame_titled` left-aligned) and individual shortcut keycaps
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
    Stop,
    Copy,
    Paste,
    Cut,
    Plug,
    Edit,
    Refresh,
    Moon,
    Wave,
    Screen,
    AudioFile,
    ChevronUp,
    Menu,
    ChevronLeft,
    ChevronRight,
    ArrowLeft,
    Sun,
    HalfCircle,
    Shuffle,
    Grid,
    ReportIssue,
    Close,
    Sound,
    SoundOff,
    Sliders,
    Panel,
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
        Icon::Stop => {
            let sq = Rect::from_center_size(c, vec2(8.4 * s, 8.4 * s));
            painter.rect_filled(sq, CornerRadius::same((1.5 * s).round() as u8), color);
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
        Icon::Paste => {
            let body = Rect::from_center_size(c + vec2(0.0, 0.8 * s), vec2(8.8 * s, 10.4 * s));
            painter.rect_stroke(body, CornerRadius::same((1.4 * s).round() as u8), st, StrokeKind::Inside);
            let clip = Rect::from_center_size(c + vec2(0.0, -4.8 * s), vec2(4.7 * s, 2.7 * s));
            painter.rect_stroke(clip, CornerRadius::same((0.7 * s).round() as u8), st, StrokeKind::Inside);
            painter.line_segment([c + vec2(-2.0 * s, 0.6 * s), c + vec2(2.0 * s, 0.6 * s)], st);
            painter.line_segment([c + vec2(-2.0 * s, 3.1 * s), c + vec2(2.0 * s, 3.1 * s)], st);
        }
        Icon::Cut => {
            let left = c + vec2(-3.8 * s, 3.5 * s);
            let right = c + vec2(3.8 * s, 3.5 * s);
            painter.circle_stroke(left, 1.9 * s, st);
            painter.circle_stroke(right, 1.9 * s, st);
            painter.line_segment([left + vec2(1.3 * s, -1.4 * s), c + vec2(4.0 * s, -5.5 * s)], st);
            painter.line_segment([right + vec2(-1.3 * s, -1.4 * s), c + vec2(-4.0 * s, -5.5 * s)], st);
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
        Icon::Edit => {
            // Crisp diagonal pencil with pointed nib.
            let body = vec![
                pos2(c.x - 4.8 * s, c.y + 4.8 * s),
                pos2(c.x - 4.2 * s, c.y + 1.6 * s),
                pos2(c.x + 2.4 * s, c.y - 5.0 * s),
                pos2(c.x + 5.0 * s, c.y - 2.4 * s),
                pos2(c.x - 1.6 * s, c.y + 4.2 * s),
                pos2(c.x - 4.8 * s, c.y + 4.8 * s),
            ];
            painter.add(Shape::line(body, st));
            painter.line_segment(
                [pos2(c.x + 1.0 * s, c.y - 3.6 * s), pos2(c.x + 3.6 * s, c.y - 1.0 * s)],
                st,
            );
        }
        Icon::Refresh => {
            // Circular clockwise arrow with crisp arrowhead at top-right (zero Unicode glyphs).
            let r = 5.0 * s;
            let a0 = 0.25_f32;
            let a1 = std::f32::consts::TAU - 0.72_f32;
            let arc: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = a0 + (a1 - a0) * (i as f32 / 16.0);
                    pos2(c.x + a.cos() * r, c.y + a.sin() * r)
                })
                .collect();
            painter.add(Shape::line(arc, st));
            let tip = pos2(c.x + a1.cos() * r, c.y + a1.sin() * r);
            painter.add(Shape::line(
                vec![
                    pos2(tip.x - 3.0 * s, tip.y + 0.2 * s),
                    tip,
                    pos2(tip.x - 0.1 * s, tip.y - 3.0 * s),
                ],
                st,
            ));
        }
        Icon::Moon => {
            // Crisp tilted crescent moon (closed outer arc + inner Bezier bite, zero Unicode).
            let r = 5.2 * s;
            let a0 = -0.85_f32;
            let a1 = -4.95_f32;
            let mut pts: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let a = a0 + (a1 - a0) * (i as f32 / 14.0);
                    pos2(c.x + a.cos() * r, c.y + a.sin() * r)
                })
                .collect();
            let p_end = *pts.last().unwrap();
            let p_start = pts[0];
            let ctrl = pos2(c.x - 0.5 * s, c.y + 0.3 * s);
            for i in 1..=10 {
                let t = i as f32 / 10.0;
                let u = 1.0 - t;
                pts.push(pos2(
                    u * u * p_end.x + 2.0 * u * t * ctrl.x + t * t * p_start.x,
                    u * u * p_end.y + 2.0 * u * t * ctrl.y + t * t * p_start.y,
                ));
            }
            painter.add(Shape::line(pts, st));
        }
        Icon::Wave => {
            let heights = [1.2, 3.2, 5.2, 3.2, 1.2];
            for (idx, h) in heights.iter().enumerate() {
                let x = c.x + (idx as f32 - 2.0) * 2.6 * s;
                painter.line_segment(
                    [pos2(x, c.y - h * s), pos2(x, c.y + h * s)],
                    st,
                );
            }
        }
        Icon::Screen => {
            let monitor = Rect::from_center_size(pos2(c.x, c.y - 1.0 * s), vec2(11.4 * s, 8.2 * s));
            painter.rect_stroke(
                monitor,
                CornerRadius::same((1.5 * s).round() as u8),
                st,
                StrokeKind::Inside,
            );
            painter.line_segment(
                [pos2(c.x, c.y + 3.1 * s), pos2(c.x, c.y + 5.2 * s)],
                st,
            );
            painter.line_segment(
                [pos2(c.x - 3.2 * s, c.y + 5.2 * s), pos2(c.x + 3.2 * s, c.y + 5.2 * s)],
                st,
            );
        }
        Icon::AudioFile => {
            let doc = vec![
                pos2(c.x - 4.4 * s, c.y - 5.6 * s),
                pos2(c.x + 1.4 * s, c.y - 5.6 * s),
                pos2(c.x + 4.4 * s, c.y - 2.6 * s),
                pos2(c.x + 4.4 * s, c.y + 5.6 * s),
                pos2(c.x - 4.4 * s, c.y + 5.6 * s),
                pos2(c.x - 4.4 * s, c.y - 5.6 * s),
            ];
            painter.add(Shape::line(doc, st));
            painter.line_segment([pos2(c.x - 1.8 * s, c.y + 0.4 * s), pos2(c.x - 1.8 * s, c.y + 3.2 * s)], st);
            painter.line_segment([pos2(c.x, c.y - 1.0 * s), pos2(c.x, c.y + 3.6 * s)], st);
            painter.line_segment([pos2(c.x + 1.8 * s, c.y + 0.4 * s), pos2(c.x + 1.8 * s, c.y + 3.2 * s)], st);
        }
        Icon::ChevronUp => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - 4.0 * s, c.y + 2.0 * s),
                    pos2(c.x, c.y - 2.4 * s),
                    pos2(c.x + 4.0 * s, c.y + 2.0 * s),
                ],
                st,
            ));
        }
        Icon::Menu => {
            for dy in [-3.6 * s, 0.0, 3.6 * s] {
                painter.line_segment([pos2(c.x - 5.2 * s, c.y + dy), pos2(c.x + 5.2 * s, c.y + dy)], st);
            }
        }
        Icon::ChevronLeft => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x + 2.2 * s, c.y - 4.2 * s),
                    pos2(c.x - 2.2 * s, c.y),
                    pos2(c.x + 2.2 * s, c.y + 4.2 * s),
                ],
                st,
            ));
        }
        Icon::ChevronRight => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - 2.2 * s, c.y - 4.2 * s),
                    pos2(c.x + 2.2 * s, c.y),
                    pos2(c.x - 2.2 * s, c.y + 4.2 * s),
                ],
                st,
            ));
        }
        Icon::ArrowLeft => {
            painter.line_segment([pos2(c.x - 4.8 * s, c.y), pos2(c.x + 5.2 * s, c.y)], st);
            painter.add(Shape::line(
                vec![
                    pos2(c.x - 1.2 * s, c.y - 3.6 * s),
                    pos2(c.x - 4.8 * s, c.y),
                    pos2(c.x - 1.2 * s, c.y + 3.6 * s),
                ],
                st,
            ));
        }
        Icon::Sun => {
            painter.circle_stroke(c, 2.7 * s, st);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sn, cs) = a.sin_cos();
                painter.line_segment(
                    [pos2(c.x + cs * 4.4 * s, c.y + sn * 4.4 * s), pos2(c.x + cs * 6.0 * s, c.y + sn * 6.0 * s)],
                    st,
                );
            }
        }
        Icon::HalfCircle => {
            let r = 5.2 * s;
            let mut left_semi = Vec::with_capacity(13);
            for i in 0..=12 {
                let a = std::f32::consts::FRAC_PI_2 + (i as f32 / 12.0) * std::f32::consts::PI;
                left_semi.push(pos2(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            painter.add(Shape::convex_polygon(left_semi, color, Stroke::NONE));
            painter.circle_stroke(c, r, st);
        }
        Icon::Shuffle => {
            // Two crossed directional arrows
            painter.add(Shape::line(
                vec![
                    pos2(c.x - 5.2 * s, c.y + 3.2 * s),
                    pos2(c.x - 1.6 * s, c.y + 3.2 * s),
                    pos2(c.x + 1.8 * s, c.y - 3.2 * s),
                    pos2(c.x + 5.0 * s, c.y - 3.2 * s),
                ],
                st,
            ));
            painter.add(Shape::line(
                vec![
                    pos2(c.x - 5.2 * s, c.y - 3.2 * s),
                    pos2(c.x - 1.6 * s, c.y - 3.2 * s),
                    pos2(c.x + 1.8 * s, c.y + 3.2 * s),
                    pos2(c.x + 5.0 * s, c.y + 3.2 * s),
                ],
                st,
            ));
            for tip_y in [-3.2 * s, 3.2 * s] {
                painter.add(Shape::line(
                    vec![
                        pos2(c.x + 3.0 * s, c.y + tip_y - 2.0 * s),
                        pos2(c.x + 5.2 * s, c.y + tip_y),
                        pos2(c.x + 3.0 * s, c.y + tip_y + 2.0 * s),
                    ],
                    st,
                ));
            }
        }
        Icon::Grid => {
            let sq = (2.1 * s).max(1.6);
            for row in -1..=1 {
                for col in -1..=1 {
                    let center = pos2(c.x + (col as f32) * 3.8 * s, c.y + (row as f32) * 3.8 * s);
                    painter.rect_filled(
                        Rect::from_center_size(center, vec2(sq, sq)),
                        CornerRadius::same(1),
                        color,
                    );
                }
            }
        }
        Icon::Close => {
            for d in [1.0, -1.0] {
                painter.line_segment([c + vec2(-3.9 * s, -3.9 * s * d), c + vec2(3.9 * s, 3.9 * s * d)], st);
            }
        }
        Icon::Sliders => {
            for (y, knob) in [(-3.2, 2.4), (3.2, -2.4)] {
                painter.line_segment([c + vec2(-6.4 * s, y * s), c + vec2((knob - 2.3) * s, y * s)], st);
                painter.line_segment([c + vec2((knob + 2.3) * s, y * s), c + vec2(6.4 * s, y * s)], st);
                painter.circle_stroke(c + vec2(knob * s, y * s), 2.3 * s, st);
            }
        }
        Icon::Panel => {
            let bar = Rect::from_center_size(c, vec2(14.0 * s, 7.6 * s));
            painter.rect_stroke(bar, CornerRadius::same((3.0 * s).round() as u8), st, StrokeKind::Inside);
            painter.circle_filled(c + vec2(-3.6 * s, 0.0), 1.5 * s, color);
            painter.line_segment([c + vec2(-0.6 * s, 0.0), c + vec2(4.2 * s, 0.0)], st);
        }
        Icon::Sound | Icon::SoundOff => {
            let body = [(-6.4, -2.1), (-4.0, -2.1), (-0.9, -5.0), (-0.9, 5.0), (-4.0, 2.1), (-6.4, 2.1)];
            painter.add(Shape::closed_line(body.map(|(x, y)| c + vec2(x * s, y * s)).to_vec(), st));
            if icon == Icon::Sound {
                for r in [2.9, 5.9] {
                    let arc = (-4..=4).map(|i| c + vec2(0.7 * s, 0.0) + Vec2::angled(i as f32 * 0.21) * r * s);
                    painter.add(Shape::line(arc.collect(), st));
                }
            } else {
                for d in [1.0, -1.0] {
                    painter.line_segment([c + vec2(2.1 * s, -2.2 * s * d), c + vec2(6.5 * s, 2.2 * s * d)], st);
                }
            }
        }
        Icon::ReportIssue => {
            // Rounded speech bubble with bottom-left tail and an interior "!"
            // positioned with generous clearance so the exclamation mark never
            // touches the bubble border even at 14-16 px.
            let bubble_sw = (1.35 * s).clamp(1.1, 2.0);
            let bubble_st = Stroke::new(bubble_sw, color);
            let left = c.x - 6.1 * s;
            let right = c.x + 6.1 * s;
            let top = c.y - 6.3 * s;
            let bottom = c.y + 4.1 * s;
            let r = (2.1 * s).max(1.4);
            let mut pts = Vec::with_capacity(24);
            let push_arc = |pts: &mut Vec<Pos2>, center: Pos2, a0: f32, a1: f32| {
                for i in 0..=4 {
                    let a = a0 + (a1 - a0) * (i as f32 / 4.0);
                    pts.push(pos2(center.x + a.cos() * r, center.y + a.sin() * r));
                }
            };
            // Top-left -> Top-right -> Bottom-right -> tail -> Bottom-left
            push_arc(&mut pts, pos2(left + r, top + r), std::f32::consts::PI, 1.5 * std::f32::consts::PI);
            push_arc(&mut pts, pos2(right - r, top + r), 1.5 * std::f32::consts::PI, std::f32::consts::TAU);
            push_arc(&mut pts, pos2(right - r, bottom - r), 0.0, std::f32::consts::FRAC_PI_2);
            pts.push(pos2(left + 4.2 * s, bottom));
            pts.push(pos2(left + 1.5 * s, bottom + 2.2 * s));
            pts.push(pos2(left + 1.8 * s, bottom));
            push_arc(&mut pts, pos2(left + r, bottom - r), std::f32::consts::FRAC_PI_2, std::f32::consts::PI);
            painter.add(Shape::closed_line(pts, bubble_st));

            let excl_st = Stroke::new((1.4 * s).clamp(1.15, 2.1), color);
            painter.line_segment(
                [pos2(c.x, c.y - 3.7 * s), pos2(c.x, c.y - 0.8 * s)],
                excl_st,
            );
            let dot_r = (0.72 * s).clamp(0.65, 1.3);
            painter.circle_filled(pos2(c.x, c.y + 1.35 * s), dot_r, color);
        }
    }
}

/// Paints a subtle circular `(?)` help indicator using crisp vector strokes.
pub fn paint_help_circle(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    p: &Palette,
    hovered: bool,
) {
    let stroke_col = if hovered {
        p.accent
    } else {
        p.muted.gamma_multiply(0.85)
    };
    if hovered {
        painter.circle_filled(center, radius, blend(p.surface, p.accent, 0.14));
    }
    painter.circle_stroke(center, radius, Stroke::new(1.25_f32, stroke_col));

    let s = (radius / 7.0).clamp(0.75, 1.35);
    let q_st = Stroke::new((1.25 * s).clamp(1.1, 1.7), stroke_col);
    let q = vec![
        pos2(center.x - 1.7 * s, center.y - 1.5 * s),
        pos2(center.x - 1.1 * s, center.y - 2.9 * s),
        pos2(center.x + 0.8 * s, center.y - 2.9 * s),
        pos2(center.x + 1.7 * s, center.y - 1.5 * s),
        pos2(center.x + 0.2 * s, center.y + 0.1 * s),
        pos2(center.x, center.y + 1.2 * s),
    ];
    painter.add(Shape::line(q, q_st));
    painter.circle_filled(
        pos2(center.x, center.y + 3.1 * s),
        (0.95 * s).clamp(0.85, 1.4),
        stroke_col,
    );
}

/// Interactive `(?)` icon that reveals a clean wrapped tooltip on hover.
pub fn help_tip_icon(ui: &mut Ui, p: &Palette, tip: &str) -> Response {
    let tip_trimmed = tip.trim();
    if tip_trimmed.is_empty() {
        return ui.allocate_exact_size(Vec2::ZERO, Sense::hover()).1;
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, tip_trimmed));
    paint_help_circle(ui.painter(), rect.center(), 7.0, p, resp.hovered());
    resp.on_hover_cursor(egui::CursorIcon::Help)
        .on_hover_ui(|ui| {
            ui.set_max_width(280.0);
            ui.add(egui::Label::new(RichText::new(tip_trimmed).size(12.2).color(p.fg)).wrap());
        })
}

fn text_with_help(
    ui: &mut Ui,
    p: &Palette,
    text: &str,
    font: FontId,
    strong: bool,
    gap: f32,
    help: Option<&str>,
) {
    let tip = help.map(str::trim).filter(|s| !s.is_empty());
    let mut rt = RichText::new(text).font(font.clone()).color(p.fg);
    if strong {
        rt = rt.strong();
    }
    if let Some(tip) = tip {
        let max_text_w = (ui.available_width() - 20.0 - gap).max(48.0);
        let natural_w = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, p.fg).size().x);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if natural_w <= max_text_w {
                ui.label(rt);
            } else {
                ui.allocate_ui_with_layout(
                    vec2(max_text_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_max_width(max_text_w);
                        ui.add(egui::Label::new(rt).wrap());
                    },
                );
            }
            help_tip_icon(ui, p, tip);
        });
    } else {
        ui.add(egui::Label::new(rt).wrap());
    }
}

/// Renders a crisp label paired with an optional inline `(?)` help tooltip icon
/// sitting directly beside the text (wrapping cleanly only when text exceeds budget).
pub fn label_with_help(
    ui: &mut Ui,
    p: &Palette,
    text: &str,
    size: f32,
    strong: bool,
    help: Option<&str>,
) {
    text_with_help(ui, p, text, FontId::proportional(size), strong, 6.0, help);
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
) -> bool {
    let has_text = !query.is_empty();
    let mut enter_submitted = false;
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
                    let edit_resp = ui.add(edit);
                    enter_submitted =
                        edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if has_text {
                        let (x_r, x_resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                        let enabled = ui.is_enabled();
                        if x_resp.hovered() {
                            ui.painter().rect_filled(
                                x_r,
                                CornerRadius::same(6),
                                blend(p.card_fill(), p.surface2, 0.7),
                            );
                        }
                        if x_resp.has_focus() {
                            ui.painter().rect_stroke(
                                x_r,
                                CornerRadius::same(6),
                                Stroke::new(2.0_f32, p.accent),
                                StrokeKind::Inside,
                            );
                        }
                        draw_close_x(
                            ui.painter(),
                            x_r.shrink(3.0),
                            if x_resp.hovered() { p.fg } else { p.muted },
                        );
                        x_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                enabled,
                                "Clear search",
                            )
                        });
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
    enter_submitted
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
                let compact = ui.available_width() < 460.0;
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
                        if x_resp.has_focus() {
                            ui.painter().rect_stroke(
                                x_rect,
                                CornerRadius::same(6),
                                Stroke::new(2.0_f32, p.accent),
                                egui::StrokeKind::Inside,
                            );
                        }
                        draw_close_x(ui.painter(), x_rect, x_col);
                        x_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Dismiss tip")
                        });
                        if x_resp
                            .on_hover_text("Dismiss tip")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            dismissed = true;
                        }
                        if !compact && !cta_label.trim().is_empty() {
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
                if compact && !cta_label.trim().is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(32.0);
                        if secondary_btn(ui, p, cta_label, true).clicked() {
                            cta_clicked = true;
                        }
                    });
                }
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

/// Paint the theme-tinted Draftr brand icon (cached on GPU per accent) in header / dock slots.
pub fn brand_mark(ui: &mut Ui, p: &Palette, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let [red, green, blue, _] = p.accent.to_srgba_unmultiplied();
    let accent = [red, green, blue];
    let cache_id = Id::new("draftr_brand_mark_tex");
    let cached = ui
        .ctx()
        .data(|d| d.get_temp::<([u8; 3], TextureHandle)>(cache_id))
        .filter(|(cached_accent, _)| *cached_accent == accent)
        .map(|(_, handle)| handle);
    let tex = cached.unwrap_or_else(|| {
        let rgba = crate::mark::rgba(128, accent, None);
        let ci = ColorImage::from_rgba_unmultiplied([128, 128], &rgba);
        let handle = ui.ctx().load_texture("draftr_brand_mark", ci, TextureOptions::LINEAR);
        ui.ctx().data_mut(|d| d.insert_temp(cache_id, (accent, handle.clone())));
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

/// Cached deterministic `64x64` procedural micro-grain tile so Textured Studio surfaces feel
/// tactile (anodized slate on dark themes, cotton-rag / stone paper on light themes) without assets.
fn canvas_grain_texture(ctx: &egui::Context, dark: bool) -> TextureHandle {
    let key = Id::new(("draftr_surface_grain_v1", dark));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    const N: usize = 64;
    let mut pixels = Vec::with_capacity(N * N);
    let mut state: u64 = if dark { 0x9e37_79b9_7f4a_7c15 } else { 0xd1b5_4a32_d192_ed03 };
    for _ in 0..(N * N) {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        let v = (z & 0xff) as u8;
        let bright = (z & 0x100) != 0;
        let col = if dark {
            if bright {
                let c = 4 + (v % 4);
                Color32::from_rgba_premultiplied(c, c, c + 1, c + 2)
            } else {
                Color32::from_rgba_premultiplied(0, 0, 0, 6 + (v % 5))
            }
        } else if bright {
            let c = 6 + (v % 5);
            Color32::from_rgba_premultiplied(c, c, c, c)
        } else {
            let a = 5 + (v % 5);
            Color32::from_rgba_premultiplied(2, 1, 0, a)
        };
        pixels.push(col);
    }
    let img = ColorImage { size: [N, N], pixels };
    let opts = TextureOptions {
        magnification: egui::TextureFilter::Linear,
        minification: egui::TextureFilter::Linear,
        wrap_mode: egui::TextureWrapMode::Repeat,
        mipmap_mode: None,
    };
    let tex = ctx.load_texture(if dark { "grain_dark" } else { "grain_light" }, img, opts);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn grain_mesh(ctx: &egui::Context, rect: Rect, dark: bool) -> Shape {
    if !rect.is_positive() {
        return Shape::Noop;
    }
    let tex = canvas_grain_texture(ctx, dark);
    let mut mesh = egui::Mesh::with_texture(tex.id());
    let uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2((rect.width() / 64.0).max(0.1), (rect.height() / 64.0).max(0.1)),
    );
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
    Shape::mesh(mesh)
}

fn rounded_rect_texture_mesh(tex_id: egui::TextureId, rect: Rect, radius: f32, tile_size: f32) -> Shape {
    use std::f32::consts::{FRAC_PI_2, PI};
    if !rect.is_positive() || !rect.is_finite() {
        return Shape::Noop;
    }
    let tile = tile_size.max(8.0);
    let r = radius.clamp(0.0, rect.width().min(rect.height()) * 0.5);
    if r <= 0.5 {
        let mut mesh = egui::Mesh::with_texture(tex_id);
        let uv = Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2((rect.width() / tile).max(0.1), (rect.height() / tile).max(0.1)),
        );
        mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
        return Shape::mesh(mesh);
    }
    let mut mesh = egui::Mesh::with_texture(tex_id);
    let uv_at = |pt: Pos2| pos2((pt.x - rect.left()) / tile, (pt.y - rect.top()) / tile);
    let center = rect.center();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: uv_at(center),
        color: Color32::WHITE,
    });
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -FRAC_PI_2, 0.0),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0, FRAC_PI_2),
        (pos2(rect.left() + r, rect.bottom() - r), FRAC_PI_2, PI),
        (pos2(rect.left() + r, rect.top() + r), PI, PI + FRAC_PI_2),
    ];
    const SEG: usize = 5;
    for (cc, a0, a1) in corners {
        for i in 0..=SEG {
            let a = a0 + (a1 - a0) * (i as f32 / SEG as f32);
            let pt = pos2(cc.x + r * a.cos(), cc.y + r * a.sin());
            mesh.vertices.push(egui::epaint::Vertex {
                pos: pt,
                uv: uv_at(pt),
                color: Color32::WHITE,
            });
        }
    }
    let ring = (mesh.vertices.len() - 1) as u32;
    for i in 0..ring {
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + ((i + 1) % ring)]);
    }
    Shape::mesh(mesh)
}

fn rounded_rect_grain_mesh(ctx: &egui::Context, rect: Rect, radius: f32, dark: bool) -> Shape {
    if !rect.is_positive() || !rect.is_finite() {
        return Shape::Noop;
    }
    let tex = canvas_grain_texture(ctx, dark);
    rounded_rect_texture_mesh(tex.id(), rect, radius, 64.0)
}

#[inline]
fn splitmix_hash(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Cached seamless 256x256 procedural material & chiaroscuro ground texture for the 8 blind-tested
/// studio themes. Keyed by `(bg, accent, material, dark)` and tiled on GPU at 0% per-frame CPU cost.
fn tactile_canvas_texture(ctx: &egui::Context, p: &Palette) -> TextureHandle {
    let key = Id::new((
        "draftr_tactile_canvas_v3",
        p.bg.to_array(),
        p.accent.to_array(),
        p.material as u8,
        p.dark,
    ));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    const N: usize = 256;
    const TAU: f32 = std::f32::consts::TAU;
    let base_r = f32::from(p.bg.r());
    let base_g = f32::from(p.bg.g());
    let base_b = f32::from(p.bg.b());
    let acc_r = f32::from(p.accent.r());
    let acc_g = f32::from(p.accent.g());
    let acc_b = f32::from(p.accent.b());
    // Blind A/B calibration: Rich (1.0x) on Dark themes, Bold Handcrafted (1.35x) on Light themes
    let gain = if p.dark { 1.0_f32 } else { 1.35_f32 };
    let fbm_tile = |u: f32, v: f32| -> f32 {
        let a = (u * TAU).sin() * (v * TAU).cos();
        let b = ((u * 2.0 + v) * TAU + 0.7).sin() * 0.50;
        let c = ((u - v * 2.0) * TAU + 1.9).cos() * 0.38;
        let d = ((u * 3.0 + v * 2.0) * TAU + 2.8).sin() * 0.22;
        (a + b + c + d) * 0.24
    };
    let mut pixels = Vec::with_capacity(N * N);
    for y in 0..N {
        let v = y as f32 / N as f32;
        let row_h = (splitmix_hash((y as u64).wrapping_mul(0x517cc1b727220a95)) & 0xff) as f32 / 255.0 - 0.5;
        for x in 0..N {
            let u = x as f32 / N as f32;
            let h = splitmix_hash(((y as u64) << 16) | (x as u64) ^ ((p.material as u64) << 32));
            let rnd = (h & 0xff) as f32 / 255.0 - 0.5;
            let qx = fbm_tile(u, v);
            let qy = fbm_tile(u + 0.37, v + 0.61);
            let cloud = fbm_tile(u + 0.18 * qx, v + 0.18 * qy);

            let (mut delta, mut tint) = match p.material {
                crate::theme::MaterialTexture::CopperplateStipple => {
                    // #1 Overall & #1 Light texture (1587.5 Elo): printmaker intaglio copperplate micro-stipple
                    let dot = if x % 3 == 0 && y % 3 == 0 {
                        if rnd > 0.0 { 8.5 } else { -8.5 }
                    } else {
                        0.0
                    };
                    let d = cloud * 8.0 + dot + rnd * 6.0;
                    let t = (cloud + 0.20).clamp(0.0, 0.55) * 0.05;
                    (d, t)
                }
                crate::theme::MaterialTexture::BrushedMetal => {
                    // #1 Dark texture (1586.1 Elo, 14W-1L): fine broken horizontal CNC brushed anodized sheen
                    let streak = ((u * 3.0 + row_h * 1.4) * TAU).sin() * 3.6 + row_h * 5.2;
                    let d = cloud * 6.5 + streak + rnd * 4.4;
                    let t = (cloud + 0.20).clamp(0.0, 0.50) * 0.04;
                    (d, t)
                }
                crate::theme::MaterialTexture::WoodLeather => {
                    // #2 Dark & Light texture (1584.4 Elo): organic roasted woodgrain & studio morocco leather
                    let wave = ((v * 5.0 + cloud * 2.1 + (u * TAU).sin() * 0.25) * TAU).sin();
                    let ring = (wave * 0.5 + 0.5).powf(1.55) - 0.45;
                    let d = cloud * 8.5 + ring * 11.5 + rnd * 5.8;
                    let t = (ring + 0.30).clamp(0.0, 0.65) * 0.065;
                    (d, t)
                }
                crate::theme::MaterialTexture::VellumFiber | crate::theme::MaterialTexture::None => {
                    // Archival stoneware / drafting vellum fibers & organic paper mottling
                    let fib1 = if (x.wrapping_mul(3) + y) % 17 == 0 && (h & 3) == 0 { -7.5 } else { 0.0 };
                    let fib2 = if (x + y.wrapping_mul(5)) % 21 == 0 && (h & 3) == 1 { 6.2 } else { 0.0 };
                    let d = cloud * 9.0 + fib1 + fib2 + rnd * 5.8;
                    let t = (cloud + 0.22).clamp(0.0, 0.50) * 0.042;
                    (d, t)
                }
            };
            delta *= gain;
            tint *= gain.min(1.25);

            let mut r = base_r + delta;
            let mut g = base_g + delta;
            let mut b = base_b + delta;
            if tint > 0.001 {
                r += (acc_r - r) * tint;
                g += (acc_g - g) * tint;
                b += (acc_b - b) * tint;
            }
            pixels.push(Color32::from_rgb(
                r.clamp(0.0, 255.0) as u8,
                g.clamp(0.0, 255.0) as u8,
                b.clamp(0.0, 255.0) as u8,
            ));
        }
    }
    let img = ColorImage { size: [N, N], pixels };
    let opts = TextureOptions {
        magnification: egui::TextureFilter::Linear,
        minification: egui::TextureFilter::Linear,
        wrap_mode: egui::TextureWrapMode::Repeat,
        mipmap_mode: None,
    };
    let tex = ctx.load_texture("tactile_canvas_v3", img, opts);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn tactile_canvas_mesh(ctx: &egui::Context, rect: Rect, p: &Palette) -> Shape {
    if !rect.is_positive() || !rect.is_finite() {
        return Shape::Noop;
    }
    let tex = tactile_canvas_texture(ctx, p);
    let mut mesh = egui::Mesh::with_texture(tex.id());
    let uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2((rect.width() / 256.0).max(0.25), (rect.height() / 256.0).max(0.25)),
    );
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
    Shape::mesh(mesh)
}

/// Cached seamless 128x128 semi-transparent tactile material surface overlay for cards, nav rails,
/// and Lantern pills on the 8 blind-tested studio themes.
fn tactile_card_grain_texture(ctx: &egui::Context, p: &Palette) -> TextureHandle {
    let key = Id::new(("draftr_tactile_card_grain_v3", p.dark, p.material as u8));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    const N: usize = 128;
    let mut pixels = Vec::with_capacity(N * N);
    for y in 0..N {
        let row_h = (splitmix_hash((y as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x42) & 0xff) as u8;
        for x in 0..N {
            let h = splitmix_hash(((y as u64) << 16) | (x as u64) ^ ((p.material as u64) << 33));
            let v = (h & 0xff) as u8;
            let bright = (h & 0x100) != 0;
            let col = match p.material {
                crate::theme::MaterialTexture::CopperplateStipple => {
                    // Printmaker copperplate micro-stipple (crisp, zero banding)
                    if x % 3 == 0 && y % 3 == 0 {
                        if bright {
                            let c = if p.dark { 10 + (v % 5) } else { 12 + (v % 6) };
                            Color32::from_rgba_premultiplied(c, c, c, c.saturating_add(2))
                        } else {
                            Color32::from_rgba_premultiplied(2, 1, 0, if p.dark { 14 } else { 15 })
                        }
                    } else if bright {
                        let c = if p.dark { 5 + (v % 4) } else { 7 + (v % 5) };
                        Color32::from_rgba_premultiplied(c, c, c, c)
                    } else {
                        Color32::from_rgba_premultiplied(1, 1, 0, if p.dark { 7 + (v % 5) } else { 7 + (v % 6) })
                    }
                }
                crate::theme::MaterialTexture::BrushedMetal => {
                    // Fine broken horizontal CNC brushed anodized sheen (no harsh CRT scanlines)
                    let brush = ((x as f32 * 0.049 + f32::from(row_h) * 0.07).sin() * 0.5 + 0.5) * 4.0;
                    let micro = (v % 6) as f32 + brush;
                    if bright {
                        let c = (4.5 + micro * 0.72) as u8;
                        Color32::from_rgba_premultiplied(c, c, c.saturating_add(1), c.saturating_add(3))
                    } else {
                        let a = if p.dark { (6.5 + micro * 0.85) as u8 } else { (6.0 + micro * 0.75) as u8 };
                        Color32::from_rgba_premultiplied(1, 1, 1, a)
                    }
                }
                crate::theme::MaterialTexture::WoodLeather => {
                    // Organic walnut / pebbled morocco leather grain
                    let wave = (y as f32 * 0.24 + (x as f32 * 0.049).sin() * 2.2).sin() * 0.5 + 0.5;
                    let a = (7.5 + wave * 11.0) as u8;
                    if bright {
                        let c = 7 + (v % 5);
                        Color32::from_rgba_premultiplied(c + 2, c, c.saturating_sub(1), c + 3)
                    } else {
                        Color32::from_rgba_premultiplied(3, 1, 0, a)
                    }
                }
                crate::theme::MaterialTexture::VellumFiber | crate::theme::MaterialTexture::None => {
                    // Fibrous stoneware / archival vellum deckle grain
                    if (x.wrapping_mul(3) + y) % 17 == 0 && (h & 3) == 0 {
                        Color32::from_rgba_premultiplied(5, 3, 2, 18)
                    } else if (x + y.wrapping_mul(5)) % 21 == 0 && (h & 3) == 1 {
                        Color32::from_rgba_premultiplied(14, 13, 12, 15)
                    } else if bright {
                        let c = 7 + (v % 6);
                        Color32::from_rgba_premultiplied(c, c, c, c)
                    } else {
                        Color32::from_rgba_premultiplied(3, 2, 1, 7 + (v % 7))
                    }
                }
            };
            pixels.push(col);
        }
    }
    let img = ColorImage { size: [N, N], pixels };
    let opts = TextureOptions {
        magnification: egui::TextureFilter::Linear,
        minification: egui::TextureFilter::Linear,
        wrap_mode: egui::TextureWrapMode::Repeat,
        mipmap_mode: None,
    };
    let tex = ctx.load_texture("tactile_card_grain_v3", img, opts);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn tactile_rounded_card_grain_mesh(
    ctx: &egui::Context,
    rect: Rect,
    radius: f32,
    p: &Palette,
) -> Shape {
    if !rect.is_positive() || !rect.is_finite() {
        return Shape::Noop;
    }
    let tex = tactile_card_grain_texture(ctx, p);
    rounded_rect_texture_mesh(tex.id(), rect, radius, 128.0)
}

/// On-brand Draftr architectural-acoustic studio emblem: sweeping `D` compass arc with outer
/// degree ticks, axis crosshairs, and 3 vertical harmonic voice bars (matching `assets/draftr-icon.png`).
fn push_draftr_studio_emblem(
    shapes: &mut Vec<Shape>,
    center: Pos2,
    radius: f32,
    minor_st: Stroke,
    major_st: Stroke,
) {
    if radius < 8.0 {
        return;
    }
    // Outer reference compass circle (whisper thin) + sweeping D compass arc (-95° .. +95°)
    shapes.push(Shape::circle_stroke(center, radius * 1.18, minor_st));
    let mut arc = Vec::with_capacity(25);
    for i in 0..=24 {
        let deg = -96.0_f32 + (i as f32 / 24.0) * 192.0;
        let rad = deg.to_radians();
        arc.push(pos2(center.x + rad.cos() * radius, center.y + rad.sin() * radius));
    }
    shapes.push(Shape::line(arc, major_st));
    // Vertical D spine & subtle cardinal calibration ticks
    shapes.push(Shape::line_segment(
        [pos2(center.x - radius * 0.44, center.y - radius * 0.96), pos2(center.x - radius * 0.44, center.y + radius * 0.96)],
        minor_st,
    ));
    for deg in [-90.0_f32, -45.0, 0.0, 45.0, 90.0, 180.0] {
        let rad = deg.to_radians();
        let p0 = pos2(center.x + rad.cos() * (radius * 1.12), center.y + rad.sin() * (radius * 1.12));
        let p1 = pos2(center.x + rad.cos() * (radius * 1.28), center.y + rad.sin() * (radius * 1.28));
        shapes.push(Shape::line_segment([p0, p1], minor_st));
    }
    // 3 harmonic voice bars inside the D arc (tall central voice bar + twin flanking bars)
    for &(dx, hh, is_center) in &[
        (-0.18_f32, 0.30_f32, false),
        (0.06, 0.56, true),
        (0.30, 0.30, false),
    ] {
        let bx = center.x + dx * radius;
        let st = if is_center {
            Stroke::new((major_st.width * 1.35).clamp(1.2, 2.4), major_st.color)
        } else {
            major_st
        };
        shapes.push(Shape::line_segment(
            [pos2(bx, center.y - hh * radius), pos2(bx, center.y + hh * radius)],
            st,
        ));
    }
}

/// Printer's / architectural registration target (`⊕` crosshair + ring).
fn push_reg_target(shapes: &mut Vec<Shape>, center: Pos2, r: f32, st: Stroke) {
    shapes.push(Shape::circle_stroke(center, r, st));
    let arm = r * 1.65;
    shapes.push(Shape::line_segment([pos2(center.x - arm, center.y), pos2(center.x + arm, center.y)], st));
    shapes.push(Shape::line_segment([pos2(center.x, center.y - arm), pos2(center.x, center.y + arm)], st));
}

/// Tactile material texture, recessed inner edge shadow, and subtle on-brand Draftr ruler &
/// compass emblem painted onto Sidebar / Desk / Compact navigation rails on Tactile 3D themes.
pub fn paint_nav_backdrop(painter: &egui::Painter, rect: Rect, p: &Palette) {
    if p.motif == crate::theme::CanvasMotif::DeckArcs {
        crate::look::paint_arcs(painter, rect, p);
        return;
    }
    if !p.tactile_3d || !rect.is_positive() || !rect.is_finite() {
        return;
    }
    let mut shapes = Vec::new();
    shapes.push(tactile_rounded_card_grain_mesh(painter.ctx(), rect, 0.0, p));

    let is_vertical = rect.height() > rect.width() * 1.2;
    let shadow_base = if p.dark { 58 } else { 20 };
    if is_vertical {
        for i in 0..3 {
            let x = rect.right() - 1.0 - i as f32;
            let a = (shadow_base / (i as u8 + 1)).max(4);
            shapes.push(Shape::line_segment(
                [pos2(x, rect.top()), pos2(x, rect.bottom())],
                Stroke::new(1.0_f32, Color32::from_black_alpha(a)),
            ));
        }
        if rect.height() >= 320.0 && rect.width() >= 130.0 {
            let tick_col = blend(p.nav, p.accent, if p.dark { 0.22 } else { 0.18 });
            let tick_minor = Stroke::new(0.8_f32, blend(p.nav, p.line, if p.dark { 0.22 } else { 0.20 }));
            let tick_major = Stroke::new(1.0_f32, tick_col);
            let mut y = rect.top() + 24.0;
            let mut idx = 0usize;
            while y < rect.bottom() - 20.0 {
                let major = idx % 4 == 0;
                let len = if major { 8.0 } else { 4.0 };
                shapes.push(Shape::line_segment(
                    [pos2(rect.left() + 2.0, y), pos2(rect.left() + 2.0 + len, y)],
                    if major { tick_major } else { tick_minor },
                ));
                y += 24.0;
                idx += 1;
            }
            let emb_minor = Stroke::new(0.9_f32, blend(p.nav, p.accent, if p.dark { 0.13 } else { 0.11 }));
            let emb_major = Stroke::new(1.2_f32, blend(p.nav, p.accent, if p.dark { 0.20 } else { 0.16 }));
            let emb_center = pos2(rect.center().x, rect.bottom() - 148.0);
            push_draftr_studio_emblem(&mut shapes, emb_center, 34.0, emb_minor, emb_major);
        }
    } else {
        for i in 0..3 {
            let y = rect.bottom() - 1.0 - i as f32;
            let a = (shadow_base / (i as u8 + 1)).max(4);
            shapes.push(Shape::line_segment(
                [pos2(rect.left(), y), pos2(rect.right(), y)],
                Stroke::new(1.0_f32, Color32::from_black_alpha(a)),
            ));
        }
    }
    painter.with_clip_rect(rect).extend(shapes);
}

/// Subtle tactile material texture, 3D specular rim + bottom lip, and on-brand Draftr compass
/// caliper craft inside the floating Lantern overlay pill for the 8 Tactile 3D Studio themes.
pub fn paint_tactile_lantern_craft(painter: &egui::Painter, rect: Rect, p: &Palette) {
    if !p.tactile_3d || !rect.is_positive() || !rect.is_finite() || rect.width() < 120.0 || rect.height() < 48.0 {
        return;
    }
    let inner = rect.shrink(1.5);
    let mut shapes = Vec::new();
    shapes.push(tactile_rounded_card_grain_mesh(painter.ctx(), inner, 18.5, p));
    // 3D top inner specular catch-light & bottom machined slab lip
    let x0 = rect.left() + 20.0;
    let x1 = rect.right() - 20.0;
    if x1 > x0 {
        shapes.push(Shape::line_segment(
            [pos2(x0, rect.top() + 1.5), pos2(x1, rect.top() + 1.5)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(if p.dark { 42 } else { 225 })),
        ));
        shapes.push(Shape::line_segment(
            [pos2(x0, rect.bottom() - 1.5), pos2(x1, rect.bottom() - 1.5)],
            Stroke::new(1.0_f32, Color32::from_black_alpha(if p.dark { 86 } else { 26 })),
        ));
    }
    // Subtle on-brand Draftr compass arcs & corner registration ticks strictly inside the pill bezel
    let arc_col = blend(p.surface, p.accent, if p.dark { 0.20 } else { 0.16 });
    let arc_st = Stroke::new(0.95_f32, arc_col);
    let orig = pos2(rect.right() - 18.0, rect.top() + 14.0);
    for &r in &[28.0_f32, 52.0, 78.0] {
        shapes.push(Shape::circle_stroke(orig, r, arc_st));
    }
    let tick_st = Stroke::new(1.0_f32, blend(p.surface, p.accent, if p.dark { 0.30 } else { 0.24 }));
    let ins = 9.0_f32;
    let arm = 5.0_f32;
    for (cx, cy, dx, dy) in [
        (rect.left() + ins, rect.top() + ins, arm, arm),
        (rect.right() - ins, rect.top() + ins, -arm, arm),
        (rect.left() + ins, rect.bottom() - ins, arm, -arm),
        (rect.right() - ins, rect.bottom() - ins, -arm, -arm),
    ] {
        shapes.push(Shape::line_segment([pos2(cx, cy), pos2(cx + dx, cy)], tick_st));
        shapes.push(Shape::line_segment([pos2(cx, cy), pos2(cx, cy + dy)], tick_st));
    }
    painter.with_clip_rect(inner).extend(shapes);
}

/// Cached seamless 256x256 dark archival sketchbook dot-grid & subtle mineral-moss GPU texture
/// for `ThemeId::PrismTrip` (`CanvasMotif::LiquidLightShow`). Computed once and tiled at 0% CPU cost.
fn prism_liquid_light_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let key = Id::new("draftr_prism_sketchbook_v2");
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return tex;
    }
    const N: usize = 256;
    const TAU: f32 = std::f32::consts::TAU;
    let mut pixels = Vec::with_capacity(N * N);
    // Subtle nocturnal slate-moss paper base with whisper-faint golden-spore & lichen wash
    let c_void = [16.0_f32, 19.0, 26.0];
    let c_moss = [28.0_f32, 42.0, 44.0];
    let c_ochre = [46.0_f32, 38.0, 28.0];
    let c_iris = [34.0_f32, 30.0, 50.0];

    let fbm_tile = |u: f32, v: f32| -> f32 {
        let a = (u * TAU).sin() * (v * TAU).cos();
        let b = ((u * 2.0 + v) * TAU + 0.7).sin() * 0.50;
        let c = ((u - v * 2.0) * TAU + 1.9).cos() * 0.40;
        (a + b + c) * 0.28 + 0.5
    };

    for y in 0..N {
        let v = y as f32 / N as f32;
        for x in 0..N {
            let u = x as f32 / N as f32;
            let qx = fbm_tile(u, v);
            let qy = fbm_tile(u + 0.37, v + 0.61);
            let f = fbm_tile(u + 0.22 * qx, v + 0.22 * qy).clamp(0.0, 1.0);

            let w_moss = (1.0 - (f - 0.36).abs() * 2.6).clamp(0.0, 1.0) * 0.34;
            let w_ochre = (1.0 - (qx - 0.64).abs() * 3.0).clamp(0.0, 1.0) * 0.22;
            let w_iris = (1.0 - (qy - 0.52).abs() * 2.8).clamp(0.0, 1.0) * 0.26;

            let mut rgb = c_void;
            for (pigment, w) in [(c_moss, w_moss), (c_ochre, w_ochre), (c_iris, w_iris)] {
                for ch in 0..3 {
                    rgb[ch] += (pigment[ch] - rgb[ch]) * w;
                }
            }
            // Subtle 32px field-journal dot grid
            let gx = x % 32;
            let gy = y % 32;
            let dx = if gx <= 16 { gx as f32 } else { (32 - gx) as f32 };
            let dy = if gy <= 16 { gy as f32 } else { (32 - gy) as f32 };
            let dot_d = dx.hypot(dy);
            if dot_d < 1.35 {
                let k = (1.35 - dot_d) * 0.14;
                rgb[0] += (216.0 - rgb[0]) * k;
                rgb[1] += (195.0 - rgb[1]) * k;
                rgb[2] += (148.0 - rgb[2]) * k;
            }
            pixels.push(Color32::from_rgb(
                rgb[0].clamp(0.0, 255.0) as u8,
                rgb[1].clamp(0.0, 255.0) as u8,
                rgb[2].clamp(0.0, 255.0) as u8,
            ));
        }
    }
    let img = ColorImage { size: [N, N], pixels };
    let opts = TextureOptions {
        magnification: egui::TextureFilter::Linear,
        minification: egui::TextureFilter::Linear,
        wrap_mode: egui::TextureWrapMode::Repeat,
        mipmap_mode: None,
    };
    let tex = ctx.load_texture("prism_sketchbook_bg", img, opts);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn prism_liquid_light_mesh(ctx: &egui::Context, rect: Rect) -> Shape {
    if !rect.is_positive() {
        return Shape::Noop;
    }
    let tex = prism_liquid_light_texture(ctx);
    let mut mesh = egui::Mesh::with_texture(tex.id());
    let uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2((rect.width() / 256.0).max(0.25), (rect.height() / 256.0).max(0.25)),
    );
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
    Shape::mesh(mesh)
}

/// Cached seamless 84x46 GPU tile for `CanvasMotif::SeigaihaWaves` (0% CPU tessellation per frame).
fn seigaiha_tile_mesh(ctx: &egui::Context, rect: Rect, minor: Color32, major: Color32) -> Shape {
    const W: usize = 84;
    const H: usize = 46;
    let key = Id::new(("draftr_seigaiha_tile_v1", minor.to_array(), major.to_array()));
    let tex = if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        tex
    } else {
        let centers: &[(f32, f32)] = &[
            (0.0, 23.0),
            (84.0, 23.0),
            (42.0, 0.0),
            (42.0, 46.0),
            (0.0, 69.0),
            (84.0, 69.0),
            (42.0, 92.0),
        ];
        let rings: &[(f32, Color32, f32)] = &[
            (40.3, major, 0.95),
            (29.4, minor, 0.80),
            (18.5, minor, 0.80),
        ];
        let mut pixels = Vec::with_capacity(W * H);
        for y in 0..H {
            let py = y as f32 + 0.5;
            for x in 0..W {
                let px = x as f32 + 0.5;
                let mut best_a = 0.0_f32;
                let mut best_c = minor;
                for &(cx, cy) in centers {
                    if py > cy + 1.0 {
                        continue;
                    }
                    let d = (px - cx).hypot(py - cy);
                    for &(r, col, half_w) in rings {
                        let cov = (1.0 - ((d - r).abs() / half_w)).clamp(0.0, 1.0);
                        if cov > best_a {
                            best_a = cov;
                            best_c = col;
                        }
                    }
                }
                if best_a <= 0.01 {
                    pixels.push(Color32::TRANSPARENT);
                } else {
                    pixels.push(Color32::from_rgba_unmultiplied(
                        best_c.r(),
                        best_c.g(),
                        best_c.b(),
                        (best_a * 255.0).round() as u8,
                    ));
                }
            }
        }
        let img = ColorImage { size: [W, H], pixels };
        let opts = TextureOptions {
            magnification: egui::TextureFilter::Linear,
            minification: egui::TextureFilter::Linear,
            wrap_mode: egui::TextureWrapMode::Repeat,
            mipmap_mode: None,
        };
        let tex = ctx.load_texture("seigaiha_tile", img, opts);
        ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
        tex
    };
    let mut mesh = egui::Mesh::with_texture(tex.id());
    let uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(rect.width() / W as f32, rect.height() / H as f32),
    );
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
    Shape::mesh(mesh)
}

/// Cached seamless 96x96 GPU dot-matrix tile using translucent ink alpha so dots blend cleanly
/// into textured paper/wood grounds instead of stamping opaque flat circles over the grain.
fn constellation_tile_mesh(
    ctx: &egui::Context,
    rect: Rect,
    base: Color32,
    minor_alpha: u8,
    major_alpha: u8,
) -> Shape {
    const N: usize = 96;
    let key = Id::new((
        "draftr_constellation_tile_v2",
        base.to_array(),
        minor_alpha,
        major_alpha,
    ));
    let tex = if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        tex
    } else {
        let mut pixels = vec![Color32::TRANSPARENT; N * N];
        for gy in (0..N).step_by(24) {
            for gx in (0..N).step_by(24) {
                let is_node = gx == 0 && gy == 0;
                let rad = if is_node { 1.35_f32 } else { 0.85_f32 };
                let alpha = if is_node { major_alpha } else { minor_alpha };
                let cx = gx as f32 + 12.0;
                let cy = gy as f32 + 12.0;
                for dy in -2..=2_i32 {
                    for dx in -2..=2_i32 {
                        let px = (cx as i32 + dx).rem_euclid(N as i32) as usize;
                        let py = (cy as i32 + dy).rem_euclid(N as i32) as usize;
                        let dist = (dx as f32).hypot(dy as f32);
                        let cov = (rad + 0.5 - dist).clamp(0.0, 1.0);
                        if cov > 0.02 {
                            pixels[py * N + px] = Color32::from_rgba_unmultiplied(
                                base.r(),
                                base.g(),
                                base.b(),
                                (cov * f32::from(alpha)).round() as u8,
                            );
                        }
                    }
                }
            }
        }
        let img = ColorImage { size: [N, N], pixels };
        let opts = TextureOptions {
            magnification: egui::TextureFilter::Linear,
            minification: egui::TextureFilter::Linear,
            wrap_mode: egui::TextureWrapMode::Repeat,
            mipmap_mode: None,
        };
        let tex = ctx.load_texture("constellation_tile_v2", img, opts);
        ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
        tex
    };
    let mut mesh = egui::Mesh::with_texture(tex.id());
    let uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(rect.width() / N as f32, rect.height() / N as f32),
    );
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
    Shape::mesh(mesh)
}

/// Cached seamless 40x40 GPU micro-dot tile for `CanvasMotif::InkyVellumDots`.
fn vellum_dots_tile_mesh(ctx: &egui::Context, rect: Rect, dot_col: Color32) -> Shape {
    const N: usize = 40;
    let key = Id::new(("draftr_vellum_dots_tile_v2", dot_col.to_array()));
    let tex = if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        tex
    } else {
        let mut pixels = vec![Color32::TRANSPARENT; N * N];
        let speck = Color32::from_rgba_unmultiplied(dot_col.r(), dot_col.g(), dot_col.b(), 48);
        for &cy in &[10_usize, 30] {
            for &cx in &[10_usize, 30] {
                pixels[cy * N + cx] = speck;
            }
        }
        let img = ColorImage { size: [N, N], pixels };
        let opts = TextureOptions {
            magnification: egui::TextureFilter::Linear,
            minification: egui::TextureFilter::Linear,
            wrap_mode: egui::TextureWrapMode::Repeat,
            mipmap_mode: None,
        };
        let tex = ctx.load_texture("vellum_dots_tile_v2", img, opts);
        ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
        tex
    };
    let mut mesh = egui::Mesh::with_texture(tex.id());
    let uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(rect.width() / N as f32, rect.height() / N as f32),
    );
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
    Shape::mesh(mesh)
}

#[inline]
fn rot_offset(origin: Pos2, dx: f32, dy: f32, cos_a: f32, sin_a: f32) -> Pos2 {
    pos2(
        origin.x + dx * cos_a - dy * sin_a,
        origin.y + dx * sin_a + dy * cos_a,
    )
}

fn push_rot_quad(
    shapes: &mut Vec<Shape>,
    center: Pos2,
    w: f32,
    h: f32,
    angle: f32,
    fill: Color32,
    stroke: Stroke,
) {
    let (s, c) = angle.sin_cos();
    let hw = w * 0.5;
    let hh = h * 0.5;
    let pts = vec![
        rot_offset(center, -hw, -hh, c, s),
        rot_offset(center, hw, -hh, c, s),
        rot_offset(center, hw, hh, c, s),
        rot_offset(center, -hw, hh, c, s),
    ];
    shapes.push(Shape::convex_polygon(pts, fill, stroke));
}

fn push_masking_tape(shapes: &mut Vec<Shape>, center: Pos2, w: f32, h: f32, angle: f32, alpha: u8) {
    let fill = Color32::from_rgba_unmultiplied(226, 212, 174, alpha);
    let edge = Color32::from_rgba_unmultiplied(242, 232, 202, alpha.saturating_add(18));
    push_rot_quad(shapes, center, w, h, angle, fill, Stroke::new(0.75_f32, edge));
}

/// Hand-drawn botanical mushroom (curved stem, partial veil ring, convex bell cap, gill lines,
/// cap speckles, and drifting spores). Optional `die_cut` renders an archival vinyl sticker border.
#[allow(clippy::too_many_arguments)]
fn push_mushroom(
    shapes: &mut Vec<Shape>,
    base: Pos2,
    scale: f32,
    tilt: f32,
    cap_fill: Option<Color32>,
    stem_col: Color32,
    ink: Color32,
    die_cut: bool,
) {
    let (s, c) = tilt.sin_cos();
    let pt = |dx: f32, dy: f32| rot_offset(base, dx * scale, dy * scale, c, s);
    let stem_pts = vec![
        pt(0.0, 0.0),
        pt(-1.4, -4.5),
        pt(0.8, -9.5),
        pt(0.3, -14.8),
        pt(0.0, -18.5),
    ];
    let mut cap_pts = Vec::with_capacity(13);
    for i in 0..=10 {
        let t = i as f32 / 10.0;
        let a = std::f32::consts::PI * (1.0 - t); // PI -> 0 (left rim over dome to right rim)
        let rx = 10.2_f32;
        let ry = 8.4_f32;
        let x = a.cos() * rx;
        // Subtle umbo peak in center of cap
        let umbo = (-((x / 3.2) * (x / 3.2))).exp() * 1.6;
        let y = -17.0 - a.sin() * ry - umbo;
        cap_pts.push(pt(x, y));
    }

    if die_cut {
        // Soft drop shadow + ivory die-cut vinyl silhouette behind cap and stem
        let sh_off = vec2(1.8 * scale, 2.4 * scale);
        let sh_col = Color32::from_rgba_unmultiplied(4, 6, 10, 88);
        let vinyl = Color32::from_rgba_unmultiplied(238, 232, 214, 212);
        let mut backing_cap = Vec::with_capacity(11);
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let a = std::f32::consts::PI * (1.0 - t);
            let x = a.cos() * 12.6;
            let y = -16.6 - a.sin() * 10.8;
            backing_cap.push(pt(x, y));
        }
        let sh_cap: Vec<Pos2> = backing_cap.iter().map(|p| *p + sh_off).collect();
        shapes.push(Shape::convex_polygon(sh_cap, sh_col, Stroke::NONE));
        let sh_stem: Vec<Pos2> = stem_pts.iter().map(|p| *p + sh_off).collect();
        shapes.push(Shape::line(sh_stem, Stroke::new((6.4 * scale).max(2.0), sh_col)));
        shapes.push(Shape::line(stem_pts.clone(), Stroke::new((6.2 * scale).max(2.0), vinyl)));
        shapes.push(Shape::convex_polygon(backing_cap, vinyl, Stroke::NONE));
    }

    // Sinuous stem + delicate veil skirt
    shapes.push(Shape::line(stem_pts.clone(), Stroke::new((2.8 * scale).max(1.0), stem_col)));
    shapes.push(Shape::line(stem_pts, Stroke::new((0.9 * scale).max(0.6), ink)));
    shapes.push(Shape::line(
        vec![pt(-2.5, -12.6), pt(0.2, -11.4), pt(2.9, -12.7)],
        Stroke::new((0.85 * scale).max(0.55), ink),
    ));

    // Cap underside shadow & fine gill striations
    let gill_fill = Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), (ink.a() / 3).max(16));
    let underside = vec![
        pt(-9.6, -17.0),
        pt(-5.0, -15.2),
        pt(0.0, -14.7),
        pt(5.0, -15.2),
        pt(9.6, -17.0),
    ];
    shapes.push(Shape::convex_polygon(underside, gill_fill, Stroke::NONE));
    for g in -3..=3 {
        let gx = g as f32 * 2.4;
        shapes.push(Shape::line_segment(
            [pt(0.0, -17.2), pt(gx, -15.4)],
            Stroke::new((0.65 * scale).max(0.45), ink),
        ));
    }

    // Bell cap fill + crisp botanical ink outline
    if let Some(fill) = cap_fill {
        shapes.push(Shape::convex_polygon(cap_pts.clone(), fill, Stroke::new((0.95 * scale).max(0.6), ink)));
        let spot_col = Color32::from_rgba_unmultiplied(245, 239, 224, if die_cut { 205 } else { 145 });
        for &(sx, sy, sr) in &[
            (-4.2_f32, -21.2_f32, 1.15_f32),
            (0.6, -23.6, 1.3),
            (4.5, -20.8, 1.05),
            (-1.2, -19.5, 0.9),
            (2.4, -22.2, 0.8),
        ] {
            shapes.push(Shape::circle_filled(pt(sx, sy), (sr * scale).max(0.7), spot_col));
        }
    } else {
        shapes.push(Shape::closed_line(cap_pts, Stroke::new((0.95 * scale).max(0.65), ink)));
    }

    // Tiny drifting spore dots above the cap
    let spore = Color32::from_rgba_unmultiplied(226, 184, 108, if die_cut { 165 } else { 95 });
    for &(sx, sy, sr) in &[(-5.5_f32, -28.0_f32, 0.9_f32), (3.2, -30.5, 1.1), (7.5, -26.2, 0.75)] {
        shapes.push(Shape::circle_filled(pt(sx, sy), (sr * scale).max(0.65), spore));
    }
}

/// Hand-drawn Fibonacci golden-ratio spiral & nested subdivision rectangles (subtle chalk geometry).
fn push_fibonacci_spiral(shapes: &mut Vec<Shape>, origin: Pos2, scale: f32, chalk: Color32, gold: Color32) {
    let box_st = Stroke::new(0.75_f32, chalk);
    // Outer golden rectangle & nested subdivisions
    let w = 130.0 * scale;
    let h = 80.3 * scale;
    let outer = Rect::from_min_size(origin, vec2(w, h));
    shapes.push(Shape::rect_stroke(outer, CornerRadius::ZERO, box_st, StrokeKind::Middle));
    // Vertical & horizontal golden-ratio partitions
    let x1 = origin.x + h;
    let y1 = origin.y + (w - h);
    let x2 = x1 + (h - (w - h));
    shapes.push(Shape::line_segment([pos2(x1, outer.top()), pos2(x1, outer.bottom())], box_st));
    shapes.push(Shape::line_segment([pos2(x1, y1), pos2(outer.right(), y1)], box_st));
    shapes.push(Shape::line_segment([pos2(x2, y1), pos2(x2, outer.bottom())], box_st));

    // Smooth logarithmic golden spiral
    let center = pos2(origin.x + w * 0.72, origin.y + h * 0.62);
    let mut pts = Vec::with_capacity(64);
    for i in 0..64 {
        let t = i as f32 / 63.0;
        let theta = t * std::f32::consts::TAU * 2.15 + 0.4;
        let r = 2.4 * scale * (0.3063 * theta).exp();
        if r > w * 0.78 {
            break;
        }
        pts.push(pos2(center.x + theta.cos() * r, center.y + theta.sin() * r));
    }
    if pts.len() >= 2 {
        shapes.push(Shape::line(pts, Stroke::new(1.1_f32, gold)));
    }
    // Fine radial construction rings around the eye of the spiral
    shapes.push(Shape::circle_stroke(center, 11.0 * scale, box_st));
    shapes.push(Shape::circle_filled(center, 1.8 * scale, gold));
}

/// Recursive organic fractal mycelium / canopy tree (depth-limited, deterministic).
fn push_fractal_tree(
    shapes: &mut Vec<Shape>,
    root: Pos2,
    len: f32,
    angle: f32,
    depth: u8,
    branch_col: Color32,
    spore_col: Color32,
) {
    if depth == 0 || len < 4.0 {
        shapes.push(Shape::circle_filled(root, 1.4, spore_col));
        return;
    }
    let tip = pos2(root.x + angle.cos() * len, root.y + angle.sin() * len);
    let width = (0.55 + depth as f32 * 0.28).min(1.8);
    shapes.push(Shape::line_segment([root, tip], Stroke::new(width, branch_col)));
    push_fractal_tree(shapes, tip, len * 0.71, angle - 0.44, depth - 1, branch_col, spore_col);
    push_fractal_tree(shapes, tip, len * 0.66, angle + 0.38, depth - 1, branch_col, spore_col);
    if depth >= 3 {
        // Fine mycelium mid-shoot
        let mid = pos2((root.x + tip.x) * 0.5, (root.y + tip.y) * 0.5);
        push_fractal_tree(shapes, mid, len * 0.45, angle + 0.72, depth - 2, branch_col, spore_col);
    }
}

/// Sacred consciousness third-eye diagram (vesica piscis arcs, concentric wave rings, radiating rays,
/// optional die-cut vinyl sticker diamond backing).
#[allow(clippy::too_many_arguments)]
fn push_consciousness_eye(
    shapes: &mut Vec<Shape>,
    center: Pos2,
    radius: f32,
    tilt: f32,
    chalk: Color32,
    gold: Color32,
    teal: Color32,
    die_cut: bool,
) {
    let (s, c) = tilt.sin_cos();
    let pt = |dx: f32, dy: f32| rot_offset(center, dx, dy, c, s);

    if die_cut {
        let sh_off = vec2(2.0, 2.8);
        let sh_col = Color32::from_rgba_unmultiplied(4, 6, 10, 92);
        let vinyl = Color32::from_rgba_unmultiplied(238, 232, 214, 214);
        let badge_fill = Color32::from_rgba_unmultiplied(26, 32, 46, 235);
        let rx = radius * 1.48;
        let ry = radius * 1.18;
        let outer = vec![pt(0.0, -ry), pt(rx, 0.0), pt(0.0, ry), pt(-rx, 0.0)];
        let inner = vec![
            pt(0.0, -ry + 3.0),
            pt(rx - 3.6, 0.0),
            pt(0.0, ry - 3.0),
            pt(-rx + 3.6, 0.0),
        ];
        shapes.push(Shape::convex_polygon(
            outer.iter().map(|p| *p + sh_off).collect(),
            sh_col,
            Stroke::NONE,
        ));
        shapes.push(Shape::convex_polygon(outer, vinyl, Stroke::NONE));
        shapes.push(Shape::convex_polygon(inner, badge_fill, Stroke::new(0.8_f32, gold)));
    } else {
        // Concentric harmonic wave rings & sacred diamond geometry
        shapes.push(Shape::circle_stroke(center, radius * 1.38, Stroke::new(0.7_f32, chalk)));
        shapes.push(Shape::circle_stroke(center, radius * 1.05, Stroke::new(0.75_f32, chalk)));
        let tri = vec![
            pt(0.0, -radius * 1.42),
            pt(radius * 1.24, radius * 0.72),
            pt(-radius * 1.24, radius * 0.72),
        ];
        shapes.push(Shape::closed_line(tri, Stroke::new(0.8_f32, chalk)));
    }

    // Vesica piscis almond eye curves
    let mut upper = Vec::with_capacity(17);
    let mut lower = Vec::with_capacity(17);
    for i in 0..=16 {
        let u = (i as f32 / 16.0) * 2.0 - 1.0; // -1 .. 1
        let x = u * radius * 0.92;
        let arch = (1.0 - u * u).max(0.0).powf(0.85) * radius * 0.48;
        upper.push(pt(x, -arch));
        lower.push(pt(x, arch));
    }
    let eye_stroke = Stroke::new(if die_cut { 1.25_f32 } else { 0.95_f32 }, gold);
    shapes.push(Shape::line(upper, eye_stroke));
    shapes.push(Shape::line(lower, eye_stroke));

    // Iris, pupil & delicate consciousness rays
    shapes.push(Shape::circle_stroke(center, radius * 0.34, Stroke::new(1.0_f32, teal)));
    shapes.push(Shape::circle_filled(
        center,
        radius * 0.24,
        Color32::from_rgba_unmultiplied(teal.r(), teal.g(), teal.b(), if die_cut { 70 } else { 36 }),
    ));
    shapes.push(Shape::circle_filled(center, radius * 0.12, gold));
    for i in 0..10 {
        let a = -std::f32::consts::PI * 0.85 + (i as f32 / 9.0) * std::f32::consts::PI * 0.70;
        let p0 = pt(a.cos() * radius * 0.66, a.sin() * radius * 0.66 - radius * 0.14);
        let p1 = pt(a.cos() * radius * 0.96, a.sin() * radius * 0.96 - radius * 0.14);
        shapes.push(Shape::line_segment([p0, p1], Stroke::new(0.75_f32, chalk)));
    }
}

/// Tilted matte paper post-it note with adhesive header band, corner fold, and tiny ink sketch.
#[allow(clippy::too_many_arguments)]
fn push_post_it_note(
    shapes: &mut Vec<Shape>,
    center: Pos2,
    w: f32,
    h: f32,
    tilt: f32,
    paper: Color32,
    ink: Color32,
    doodle_kind: u8,
) {
    let (s, c) = tilt.sin_cos();
    let pt = |dx: f32, dy: f32| rot_offset(center, dx, dy, c, s);
    let hw = w * 0.5;
    let hh = h * 0.5;

    // Grounded paper shadow
    push_rot_quad(
        shapes,
        center + vec2(2.5, 3.5),
        w,
        h,
        tilt,
        Color32::from_rgba_unmultiplied(4, 6, 10, 76),
        Stroke::NONE,
    );
    // Matte paper square + subtle edge
    let edge = Color32::from_rgba_unmultiplied(
        paper.r().saturating_sub(28),
        paper.g().saturating_sub(28),
        paper.b().saturating_sub(24),
        paper.a(),
    );
    push_rot_quad(shapes, center, w, h, tilt, paper, Stroke::new(0.8_f32, edge));
    // Darker adhesive strip at top
    let strip_col = Color32::from_rgba_unmultiplied(
        paper.r().saturating_sub(20),
        paper.g().saturating_sub(20),
        paper.b().saturating_sub(18),
        paper.a(),
    );
    let strip_h = (h * 0.18).clamp(5.0, 12.0);
    push_rot_quad(
        shapes,
        pt(0.0, -hh + strip_h * 0.5),
        w - 1.0,
        strip_h,
        tilt,
        strip_col,
        Stroke::NONE,
    );
    // Curled bottom-right corner crease
    let curl = (w.min(h) * 0.18).clamp(5.0, 10.0);
    let fold_pts = vec![pt(hw - curl, hh), pt(hw, hh - curl), pt(hw - curl, hh - curl)];
    shapes.push(Shape::convex_polygon(fold_pts, edge, Stroke::NONE));

    // Tiny hand-drawn sketch on the sticky note
    let st = Stroke::new(0.85_f32, ink);
    match doodle_kind % 3 {
        0 => {
            // Mini mushroom + 2 wavy note lines
            let m_base = pt(-hw * 0.25, hh * 0.42);
            push_mushroom(shapes, m_base, (w / 56.0).clamp(0.45, 1.0), tilt, None, ink, ink, false);
            for row in 0..3 {
                let ry = -hh * 0.12 + row as f32 * (h * 0.17);
                let mut line = Vec::with_capacity(6);
                for k in 0..6 {
                    let u = k as f32 / 5.0;
                    let lx = hw * 0.08 + u * (hw * 0.68);
                    let ly = ry + ((k % 2) as f32 - 0.5) * 1.4;
                    line.push(pt(lx, ly));
                }
                shapes.push(Shape::line(line, st));
            }
        }
        1 => {
            // Mini spiral + consciousness eye doodle
            let sc = pt(0.0, hh * 0.08);
            let mut sp = Vec::with_capacity(28);
            for i in 0..28 {
                let t = i as f32 / 27.0;
                let a = t * std::f32::consts::TAU * 2.0;
                let r = t * (w.min(h) * 0.24);
                sp.push(pt(a.cos() * r, hh * 0.08 + a.sin() * r));
            }
            shapes.push(Shape::line(sp, st));
            shapes.push(Shape::circle_filled(sc, 1.4, ink));
            shapes.push(Shape::line(
                vec![pt(-hw * 0.62, hh * 0.58), pt(0.0, hh * 0.55), pt(hw * 0.42, hh * 0.60)],
                st,
            ));
        }
        _ => {
            // Mini Sierpinski fractal triangle + wave note
            let r = w.min(h) * 0.24;
            let cy = hh * 0.05;
            let a = pt(0.0, cy - r);
            let b = pt(r * 0.92, cy + r * 0.72);
            let d = pt(-r * 0.92, cy + r * 0.72);
            shapes.push(Shape::closed_line(vec![a, b, d], st));
            let ab = pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            let bd = pos2((b.x + d.x) * 0.5, (b.y + d.y) * 0.5);
            let da = pos2((d.x + a.x) * 0.5, (d.y + a.y) * 0.5);
            shapes.push(Shape::closed_line(vec![ab, bd, da], st));
            shapes.push(Shape::line(
                vec![pt(-hw * 0.60, hh * 0.60), pt(hw * 0.38, hh * 0.58)],
                st,
            ));
        }
    }
}

/// Subtle, deterministic sketchbook ephemera hanging off or peeking from behind card borders on
/// `ThemeId::PrismTrip` (post-it tabs, sprouting mycelium mushrooms, corner masking tape, and
/// mini die-cut corner stickers). Returns `(behind_card_shapes, over_corner_shapes)` strictly
/// outside inner text/button areas so legibility and hit targets stay 100% unobstructed.
fn prism_card_ephemera(rect: Rect, seed: u64, allow_top_sprouts: bool) -> (Vec<Shape>, Vec<Shape>) {
    if !rect.is_positive() || !rect.is_finite() || rect.width() < 220.0 || rect.height() < 72.0 {
        return (Vec::new(), Vec::new());
    }
    let mut behind = Vec::new();
    let mut over = Vec::new();
    let variant = (seed % 3) as u8;
    let gold = Color32::from_rgba_unmultiplied(226, 164, 76, 155);
    let coral = Color32::from_rgba_unmultiplied(216, 110, 96, 205);
    let ochre = Color32::from_rgba_unmultiplied(214, 164, 78, 210);
    let stem = Color32::from_rgba_unmultiplied(228, 220, 198, 200);
    let ink = Color32::from_rgba_unmultiplied(36, 32, 24, 185);
    let dark_ink = Color32::from_rgba_unmultiplied(22, 20, 18, 200);

    match variant {
        0 => {
            // Sticky post-it tab peeking out behind the top-right edge + subtle corner masking tape
            let tab_paper = Color32::from_rgba_unmultiplied(216, 196, 126, 205);
            let tab_center = pos2(rect.right() + 1.0, rect.top() + 26.0);
            push_post_it_note(&mut behind, tab_center, 24.0, 26.0, 0.14, tab_paper, ink, 1);
            push_masking_tape(&mut over, pos2(rect.right() - 10.0, rect.top() + 2.0), 22.0, 6.5, 0.58, 52);
        }
        1 => {
            // Pair of slender mushrooms sprouting up off the top-right card rim + bottom-right tape
            if allow_top_sprouts {
                let m1 = pos2(rect.right() - 30.0, rect.top() + 1.5);
                let m2 = pos2(rect.right() - 18.0, rect.top() + 1.5);
                push_mushroom(&mut behind, m1, 0.52, -0.14, Some(coral), stem, dark_ink, false);
                push_mushroom(&mut behind, m2, 0.36, 0.18, Some(ochre), stem, dark_ink, false);
            } else {
                let tab_paper = Color32::from_rgba_unmultiplied(155, 184, 160, 200);
                push_post_it_note(
                    &mut behind,
                    pos2(rect.right() + 1.0, rect.bottom() - 28.0),
                    24.0,
                    24.0,
                    -0.12,
                    tab_paper,
                    ink,
                    2,
                );
            }
            push_masking_tape(&mut over, pos2(rect.right() - 10.0, rect.bottom() - 2.0), 22.0, 6.5, -0.56, 48);
        }
        _ => {
            // Sage post-it scrap peeking out from behind the lower-right edge + tiny mushroom on rim
            let sage = Color32::from_rgba_unmultiplied(158, 184, 162, 198);
            push_post_it_note(
                &mut behind,
                pos2(rect.right() - 18.0, rect.bottom() + 1.0),
                28.0,
                20.0,
                -0.11,
                sage,
                ink,
                0,
            );
            if allow_top_sprouts {
                push_mushroom(
                    &mut behind,
                    pos2(rect.right() - 22.0, rect.top() + 1.5),
                    0.44,
                    0.12,
                    Some(ochre),
                    stem,
                    dark_ink,
                    false,
                );
            }
            // Delicate golden sketchbook tick flourish along top-right rim
            over.push(Shape::line_segment(
                [pos2(rect.right() - 78.0, rect.top() + 1.0), pos2(rect.right() - 16.0, rect.top() + 1.0)],
                Stroke::new(1.2_f32, gold),
            ));
        }
    }
    (behind, over)
}

fn stable_title_seed(title: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in title.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Paint subtle Prism Trip bezel ephemera strictly inside the floating Lantern card rect
/// (preserving Win32 window bounds, DWM transparency, and all interactive controls).
pub fn paint_prism_lantern_accent(painter: &egui::Painter, rect: Rect) {
    if !rect.is_positive() || !rect.is_finite() || rect.width() < 180.0 || rect.height() < 64.0 {
        return;
    }
    let mut shapes = Vec::new();
    let chalk = Color32::from_rgba_unmultiplied(226, 212, 178, 34);
    let gold = Color32::from_rgba_unmultiplied(226, 164, 76, 62);
    let teal = Color32::from_rgba_unmultiplied(91, 217, 164, 52);
    push_masking_tape(&mut shapes, pos2(rect.right() - 16.0, rect.top() + 9.0), 24.0, 6.5, 0.56, 44);
    push_consciousness_eye(
        &mut shapes,
        pos2(rect.right() - 28.0, rect.top() + 34.0),
        12.0,
        0.08,
        chalk,
        gold,
        teal,
        false,
    );
    painter.with_clip_rect(rect).extend(shapes);
}

/// Paint whisper-faint generative backdrop motifs behind app surfaces (`DraftingGrid`,
/// `BeaconFresnel`, `SeigaihaWaves`, `CymaticIsobars`, `HarmonicConstellation`, `InkyVellumDots`,
/// `WoodcutPress`, and `LiquidLightShow`), plus tactile micro-grain on Textured Studio themes.
pub fn paint_canvas_grid(painter: &egui::Painter, rect: Rect, p: &Palette) {
    if p.motif == crate::theme::CanvasMotif::DeckArcs {
        crate::look::paint_arcs(painter, rect, p);
        return;
    }
    let Some((base, minor_w, major_w)) = p.grid else { return };
    if !rect.is_positive() || !rect.is_finite() {
        return;
    }
    let minor_col = blend(p.bg, base, f32::from(minor_w) / 255.0);
    let major_col = blend(p.bg, base, f32::from(major_w) / 255.0);
    let focal_col = blend(p.bg, base, (f32::from(major_w) * 1.42).min(72.0) / 255.0);
    let minor_st = Stroke::new(if p.tactile_3d { 0.95_f32 } else { 0.8_f32 }, minor_col);
    let major_st = Stroke::new(if p.tactile_3d { 1.25_f32 } else { 1.05_f32 }, major_col);
    let focal_st = Stroke::new(1.35_f32, focal_col);

    match p.motif {
        crate::theme::CanvasMotif::None
        | crate::theme::CanvasMotif::DeckArcs
        | crate::theme::CanvasMotif::Plain => return,
        crate::theme::CanvasMotif::AcousticSchematic => {
            // Kiln Clay: Vellum fiber paper + translucent 24px registration micro-dots + Draftr D-caliper protractor + VU dB ladder
            let mut shapes = vec![
                tactile_canvas_mesh(painter.ctx(), rect, p),
                constellation_tile_mesh(painter.ctx(), rect, base, minor_w, major_w),
            ];
            let w = rect.width();
            let h = rect.height();
            let origin = pos2(rect.right() - w * 0.14, rect.top() + h * 0.14);
            for &(r, is_major) in &[(68.0_f32, false), (128.0, true), (196.0, false), (272.0, true)] {
                shapes.push(Shape::circle_stroke(origin, r, if is_major { major_st } else { minor_st }));
            }
            // 15° caliper vernier ticks along r = 128..138
            for deg_i in 0..24 {
                let rad = (deg_i as f32 * 15.0).to_radians();
                let is_maj = deg_i % 3 == 0;
                let r0 = 124.0_f32;
                let r1 = if is_maj { 140.0 } else { 133.0 };
                shapes.push(Shape::line_segment(
                    [
                        pos2(origin.x + rad.cos() * r0, origin.y + rad.sin() * r0),
                        pos2(origin.x + rad.cos() * r1, origin.y + rad.sin() * r1),
                    ],
                    if is_maj { focal_st } else { minor_st },
                ));
            }
            // 45° architectural caliper construction chords
            for deg in [120.0_f32, 135.0, 150.0, 165.0] {
                let rad = deg.to_radians();
                let len = w.hypot(h) * 0.42;
                shapes.push(Shape::line_segment(
                    [origin, pos2(origin.x + rad.cos() * len, origin.y + rad.sin() * len)],
                    minor_st,
                ));
            }
            push_draftr_studio_emblem(&mut shapes, origin, 32.0, minor_st, focal_st);

            // Right-margin vertical studio dB / VU calibration ladder
            if w >= 160.0 && h >= 120.0 {
                let rx = rect.right() - 10.0;
                shapes.push(Shape::line_segment([pos2(rx, rect.top() + 18.0), pos2(rx, rect.bottom() - 18.0)], minor_st));
                let mut y = rect.top() + 24.0;
                let mut idx = 0usize;
                while y < rect.bottom() - 20.0 {
                    let is_maj = idx % 4 == 0;
                    let len = if is_maj { 13.0 } else { 6.5 };
                    shapes.push(Shape::line_segment(
                        [pos2(rx - len, y), pos2(rx, y)],
                        if is_maj { focal_st } else { minor_st },
                    ));
                    y += 16.0;
                    idx += 1;
                }
            }
            // Twin phase-locked studio oscilloscope standing-wave envelopes across lower third
            let step = (w / 36.0).clamp(8.0, 22.0);
            let amp = (h * 0.036).clamp(4.0, 24.0);
            for &(y_frac, phase, is_maj) in &[(0.74_f32, 0.0_f32, true), (0.81, 1.35, false), (0.88, 2.5, true)] {
                let base_y = rect.top() + h * y_frac;
                let mut pts = Vec::new();
                let mut x = rect.left();
                loop {
                    let u = ((x - rect.left()) / w.max(1.0)) * std::f32::consts::TAU;
                    let env = (u * 0.5).sin().abs().max(0.35);
                    let dy = (u * 2.0 + phase).sin() * amp * env + (u * 4.0 - phase).cos() * (amp * 0.28);
                    pts.push(pos2(x, base_y + dy));
                    if x >= rect.right() {
                        break;
                    }
                    x = (x + step).min(rect.right());
                }
                shapes.push(Shape::line(pts, if is_maj { major_st } else { minor_st }));
            }
            if w >= 120.0 && h >= 80.0 {
                for corner in [
                    pos2(rect.left() + 16.0, rect.top() + 16.0),
                    pos2(rect.left() + 16.0, rect.bottom() - 16.0),
                ] {
                    push_reg_target(&mut shapes, corner, 4.0, focal_st);
                }
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::TopographicContours => {
            // Titanium Black (#1 Dark pattern, 1573.9 Elo, 11W-2L): Pure multi-ridge sculpted topographic
            // terrain elevation contours across the full desk + upper-right Draftr survey compass (zero Seigaiha).
            let mut shapes = vec![tactile_canvas_mesh(painter.ctx(), rect, p)];
            let w = rect.width();
            let h = rect.height();
            let step = (w / 36.0).clamp(8.0, 22.0);
            let amp = (h * 0.042).clamp(5.0, 30.0);
            for band in 0..9 {
                let base_y = rect.top() + h * (0.08 + band as f32 * 0.105);
                let phase = band as f32 * 0.74;
                let mut pts = Vec::new();
                let mut x = rect.left();
                loop {
                    let u = ((x - rect.left()) / w.max(1.0)) * std::f32::consts::TAU;
                    let dy = (u * 1.1 + phase).sin() * amp
                        + (u * 2.25 - phase * 0.55).cos() * (amp * 0.44)
                        + (u * 3.6 + phase * 0.35).sin() * (amp * 0.18);
                    pts.push(pos2(x, base_y + dy));
                    if x >= rect.right() {
                        break;
                    }
                    x = (x + step).min(rect.right());
                }
                let st = if band % 3 == 0 {
                    focal_st
                } else if band % 2 == 0 {
                    major_st
                } else {
                    minor_st
                };
                shapes.push(Shape::line(pts, st));
            }
            if w >= 180.0 && h >= 120.0 {
                let c = pos2(rect.right() - 62.0, rect.top() + 62.0);
                shapes.push(Shape::circle_stroke(c, 46.0, major_st));
                shapes.push(Shape::circle_stroke(c, 78.0, minor_st));
                push_draftr_studio_emblem(&mut shapes, c, 28.0, minor_st, focal_st);
                for corner in [
                    pos2(rect.left() + 18.0, rect.top() + 18.0),
                    pos2(rect.right() - 18.0, rect.bottom() - 18.0),
                    pos2(rect.left() + 18.0, rect.bottom() - 18.0),
                ] {
                    push_reg_target(&mut shapes, corner, 4.0, focal_st);
                }
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::IsometricDraft => {
            // Arctic Fjord (#2 Dark pattern, 1562.6 Elo, 10W-2L): 30° isometric architectural axonometric
            // drafting mesh + corner survey registration targets & Draftr compass emblem.
            let mut shapes = vec![tactile_canvas_mesh(painter.ctx(), rect, p)];
            let w = rect.width();
            let h = rect.height();
            let sp = 34.0_f32;
            let inv_tan30 = 1.732_050_8_f32; // 1 / tan(30°) = sqrt(3)
            let dx_span = h * inv_tan30;

            let mut x = (rect.left() / sp).ceil() * sp;
            let mut col_i = 0usize;
            while x < rect.right() {
                let st = if col_i.is_multiple_of(3) { major_st } else { minor_st };
                shapes.push(Shape::line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], st));
                x += sp;
                col_i += 1;
            }
            let start_k = -(dx_span / sp).ceil() as i32 - 1;
            let end_k = ((w + dx_span) / sp).ceil() as i32 + 1;
            for k in start_k..=end_k {
                let st = if k.rem_euclid(3) == 0 { major_st } else { minor_st };
                let x0 = rect.left() + k as f32 * sp;
                shapes.push(Shape::line_segment(
                    [pos2(x0, rect.top()), pos2(x0 + dx_span, rect.bottom())],
                    st,
                ));
                shapes.push(Shape::line_segment(
                    [pos2(x0, rect.top()), pos2(x0 - dx_span, rect.bottom())],
                    st,
                ));
            }
            if w >= 180.0 && h >= 120.0 {
                let c = pos2(rect.right() - 62.0, rect.top() + 62.0);
                shapes.push(Shape::circle_stroke(c, 50.0, major_st));
                push_draftr_studio_emblem(&mut shapes, c, 28.0, minor_st, focal_st);
                for corner in [
                    pos2(rect.left() + 18.0, rect.top() + 18.0),
                    pos2(rect.right() - 18.0, rect.bottom() - 18.0),
                    pos2(rect.left() + 18.0, rect.bottom() - 18.0),
                ] {
                    push_reg_target(&mut shapes, corner, 4.0, focal_st);
                }
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::GoldenRatioPlate => {
            // Walnut & Brass / Rose Quartz: Organic wood/leather grain + translucent micro-dots + Vitruvian Fibonacci spiral
            let mut shapes = vec![
                tactile_canvas_mesh(painter.ctx(), rect, p),
                constellation_tile_mesh(painter.ctx(), rect, base, minor_w, major_w),
            ];
            let w = rect.width();
            let h = rect.height();
            let rule_col = blend(p.bg, p.accent, 0.24);
            let mx = rect.left() + 18.0;
            if w > 96.0 {
                shapes.push(Shape::line_segment([pos2(mx, rect.top()), pos2(mx, rect.bottom())], Stroke::new(1.2_f32, rule_col)));
                shapes.push(Shape::line_segment([pos2(mx + 4.0, rect.top()), pos2(mx + 4.0, rect.bottom())], minor_st));
                let mut y = rect.top() + 36.0;
                while y < rect.bottom() - 24.0 {
                    shapes.push(Shape::line_segment([pos2(mx - 5.0, y), pos2(mx + 4.0, y)], major_st));
                    y += 48.0;
                }
            }
            // Engraved Vitruvian Fibonacci golden-ratio drafting plate in upper-right
            let fib_scale = (w / 560.0).clamp(0.75, 1.45);
            let fib_origin = pos2(rect.right() - 148.0 * fib_scale, rect.top() + 20.0);
            push_fibonacci_spiral(&mut shapes, fib_origin, fib_scale, major_col, focal_col);
            // Lower-left orthographic compass quadrant arcs & horizon drafting line
            let qc = pos2(rect.left() + 28.0, rect.bottom() - 24.0);
            for &(r, is_maj) in &[(76.0_f32, true), (136.0, false), (204.0, true)] {
                shapes.push(Shape::circle_stroke(qc, r, if is_maj { major_st } else { minor_st }));
            }
            if w >= 220.0 && h >= 140.0 {
                push_draftr_studio_emblem(&mut shapes, pos2(rect.left() + 62.0, rect.bottom() - 62.0), 26.0, minor_st, focal_st);
                shapes.push(Shape::line_segment(
                    [pos2(rect.left() + 22.0, rect.bottom() - 28.0), pos2(rect.right() - 18.0, rect.bottom() - 28.0)],
                    minor_st,
                ));
                push_reg_target(&mut shapes, pos2(rect.right() - 18.0, rect.bottom() - 28.0), 4.5, focal_st);
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::LiquidLightShow => {
            let mut shapes = Vec::new();
            shapes.push(prism_liquid_light_mesh(painter.ctx(), rect));

            let w = rect.width();
            let h = rect.height();
            let wide = w >= 620.0;
            let chalk = Color32::from_rgba_unmultiplied(232, 222, 198, if wide { 28 } else { 22 });
            let chalk_mid = Color32::from_rgba_unmultiplied(232, 222, 198, if wide { 42 } else { 30 });
            let gold_sketch = Color32::from_rgba_unmultiplied(226, 164, 76, if wide { 46 } else { 32 });
            let teal_sketch = Color32::from_rgba_unmultiplied(91, 217, 164, if wide { 38 } else { 26 });
            let coral_sticker = Color32::from_rgba_unmultiplied(214, 108, 92, 178);
            let ochre_sticker = Color32::from_rgba_unmultiplied(214, 162, 74, 178);
            let stem_sticker = Color32::from_rgba_unmultiplied(232, 224, 202, 182);
            let ink_dark = Color32::from_rgba_unmultiplied(30, 26, 22, 170);

            // 1. Subtle chalk Fibonacci golden-ratio spiral in upper-right desk margin
            let fib_scale = (w / 900.0).clamp(0.55, 1.05);
            push_fibonacci_spiral(
                &mut shapes,
                pos2(rect.right() - 148.0 * fib_scale, rect.top() + 26.0),
                fib_scale,
                chalk,
                gold_sketch,
            );

            // 2. Recursive fractal mycelium canopy growing gently from lower-left outer edge
            push_fractal_tree(
                &mut shapes,
                pos2(rect.left() + if wide { 24.0 } else { 14.0 }, rect.bottom() - 16.0),
                (h * if wide { 0.082 } else { 0.068 }).clamp(22.0, 54.0),
                -std::f32::consts::FRAC_PI_2 + 0.16,
                4,
                chalk_mid,
                teal_sketch,
            );

            // 3. Consciousness third-eye sacred geometry sketch in lower-right outer margin
            push_consciousness_eye(
                &mut shapes,
                pos2(rect.right() - if wide { 56.0 } else { 36.0 }, rect.bottom() - 108.0),
                (w * 0.036).clamp(18.0, 34.0),
                -0.12,
                chalk,
                gold_sketch,
                teal_sketch,
                false,
            );

            // 4. Botanical mushroom ink study tucked on the far-left edge
            push_mushroom(
                &mut shapes,
                pos2(rect.left() + if wide { 18.0 } else { 10.0 }, rect.top() + h * 0.58),
                if wide { 0.98 } else { 0.72 },
                0.10,
                None,
                chalk_mid,
                chalk_mid,
                false,
            );
            if wide {
                push_mushroom(
                    &mut shapes,
                    pos2(rect.left() + 31.0, rect.top() + h * 0.60),
                    0.66,
                    -0.16,
                    None,
                    chalk_mid,
                    chalk_mid,
                    false,
                );
            }

            // 5. Tactile die-cut stickers & tilted matte post-it notes in wide outer desk margins
            //    (kept off narrow Compact canvas so un-carded Recent rows stay 100% crisp)
            if wide {
                let st_base = pos2(rect.left() + 28.0, rect.bottom() - 22.0);
                push_mushroom(
                    &mut shapes,
                    st_base,
                    0.88,
                    -0.15,
                    Some(coral_sticker),
                    stem_sticker,
                    ink_dark,
                    true,
                );
                push_mushroom(
                    &mut shapes,
                    st_base + vec2(15.0, 3.0),
                    0.58,
                    0.18,
                    Some(ochre_sticker),
                    stem_sticker,
                    ink_dark,
                    true,
                );

                let note_sage = Color32::from_rgba_unmultiplied(154, 180, 158, 152);
                let note_canary = Color32::from_rgba_unmultiplied(214, 194, 124, 152);
                let note_ink = Color32::from_rgba_unmultiplied(36, 34, 28, 165);
                push_post_it_note(
                    &mut shapes,
                    pos2(rect.right() - 36.0, rect.bottom() - 40.0),
                    50.0,
                    48.0,
                    0.10,
                    note_sage,
                    note_ink,
                    1,
                );
                push_masking_tape(
                    &mut shapes,
                    pos2(rect.right() - 38.0, rect.bottom() - 64.0),
                    22.0,
                    6.5,
                    -0.08,
                    50,
                );
                push_post_it_note(
                    &mut shapes,
                    pos2(rect.left() + 42.0, rect.top() + 84.0),
                    48.0,
                    46.0,
                    -0.09,
                    note_canary,
                    note_ink,
                    0,
                );
                push_consciousness_eye(
                    &mut shapes,
                    pos2(rect.right() - 34.0, rect.top() + h * 0.62),
                    15.5,
                    0.12,
                    Color32::from_rgba_unmultiplied(235, 224, 198, 118),
                    Color32::from_rgba_unmultiplied(226, 164, 76, 185),
                    Color32::from_rgba_unmultiplied(91, 217, 164, 180),
                    true,
                );
            }

            if p.textured {
                shapes.push(grain_mesh(painter.ctx(), rect, true));
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::SeigaihaWaves => {
            // Authentic Japanese woodblock concentric Seigaiha wave scallops (cached GPU tile)
            let mut shapes = vec![seigaiha_tile_mesh(painter.ctx(), rect, minor_col, major_col)];
            if p.textured {
                shapes.push(grain_mesh(painter.ctx(), rect, p.dark));
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::CymaticIsobars => {
            // Calm multi-octave acoustic cymatic elevation contours (Rose Pine / Rose Dawn + upgraded Chladni plate on Sage Mineral)
            let mut shapes = Vec::new();
            if p.tactile_3d {
                shapes.push(tactile_canvas_mesh(painter.ctx(), rect, p));
            }
            let w = rect.width();
            let h = rect.height();
            let step = (w / 32.0).clamp(10.0, 24.0);
            let amp = (h * 0.036).clamp(4.0, 24.0);
            for band in 0..8 {
                let base_y = rect.top() + h * (0.10 + band as f32 * 0.115);
                let phase = band as f32 * 0.68;
                let mut pts = Vec::new();
                let mut x = rect.left();
                loop {
                    let u = ((x - rect.left()) / w.max(1.0)) * std::f32::consts::TAU;
                    let dy = (u * 1.2 + phase).sin() * amp
                        + (u * 2.4 - phase * 0.5).cos() * (amp * 0.40);
                    pts.push(pos2(x, base_y + dy));
                    if x >= rect.right() {
                        break;
                    }
                    x = (x + step).min(rect.right());
                }
                shapes.push(Shape::line(pts, if band % 3 == 0 { major_st } else { minor_st }));
            }
            if p.tactile_3d && w >= 160.0 && h >= 120.0 {
                // Chladni 6-petal standing-wave nodal rosette & resonance rings in upper-right
                let rc = pos2(rect.right() - w * 0.14, rect.top() + h * 0.18);
                for &(r_base, is_maj) in &[(64.0_f32, true), (112.0, false)] {
                    let mut petal = Vec::with_capacity(73);
                    for i in 0..=72 {
                        let theta = (i as f32 / 72.0) * std::f32::consts::TAU;
                        let r = r_base * (1.0 + 0.20 * (6.0 * theta).cos());
                        petal.push(pos2(rc.x + theta.cos() * r, rc.y + theta.sin() * r));
                    }
                    shapes.push(Shape::line(petal, if is_maj { focal_st } else { major_st }));
                }
                for &r in &[88.0_f32, 152.0] {
                    shapes.push(Shape::circle_stroke(rc, r, minor_st));
                }
                for deg_i in 0..6 {
                    let rad = (deg_i as f32 * 30.0).to_radians();
                    shapes.push(Shape::line_segment(
                        [
                            pos2(rc.x - rad.cos() * 140.0, rc.y - rad.sin() * 140.0),
                            pos2(rc.x + rad.cos() * 140.0, rc.y + rad.sin() * 140.0),
                        ],
                        minor_st,
                    ));
                }
                push_draftr_studio_emblem(&mut shapes, pos2(rect.left() + 56.0, rect.bottom() - 56.0), 28.0, minor_st, focal_st);
                for corner in [
                    pos2(rect.left() + 18.0, rect.top() + 18.0),
                    pos2(rect.right() - 18.0, rect.bottom() - 18.0),
                ] {
                    push_reg_target(&mut shapes, corner, 4.0, focal_st);
                }
            } else if p.textured {
                shapes.push(grain_mesh(painter.ctx(), rect, p.dark));
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::HarmonicConstellation => {
            // Precision 24px dot-matrix GPU tile + subtle golden-ratio orbital arcs (Mocha Velvet)
            let mut shapes = vec![constellation_tile_mesh(
                painter.ctx(),
                rect,
                base,
                minor_w,
                major_w,
            )];
            let orb_c = pos2(rect.right() - 28.0, rect.top() + 28.0);
            for &r in &[96.0_f32, 168.0, 260.0] {
                shapes.push(Shape::circle_stroke(orb_c, r, minor_st));
            }
            if p.textured {
                shapes.push(grain_mesh(painter.ctx(), rect, p.dark));
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::InkyVellumDots => {
            // Steph Ango / Flexoki inspired fountain-pen micro-dot GPU tile + left architect margin rule
            let mut shapes = vec![vellum_dots_tile_mesh(painter.ctx(), rect, base)];
            let rule_col = blend(p.bg, p.rec, 0.14);
            let mx = rect.left() + 22.0;
            if rect.width() > 96.0 {
                shapes.push(Shape::line_segment(
                    [pos2(mx, rect.top()), pos2(mx, rect.bottom())],
                    Stroke::new(1.0_f32, rule_col),
                ));
                shapes.push(Shape::line_segment(
                    [pos2(mx + 3.5, rect.top()), pos2(mx + 3.5, rect.bottom())],
                    Stroke::new(0.75_f32, minor_col),
                ));
            }
            if p.textured {
                shapes.push(grain_mesh(painter.ctx(), rect, p.dark));
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::BeaconFresnel | crate::theme::CanvasMotif::WoodcutPress => {
            let mut shapes = Vec::new();
            if p.tactile_3d {
                shapes.push(tactile_canvas_mesh(painter.ctx(), rect, p));
            }
            let w = rect.width();
            let h = rect.height();
            let step = (w / 28.0).clamp(10.0, 28.0);
            let amp = (h * 0.034).clamp(3.5, 24.0);
            let bands: &[(f32, f32, f32, bool)] = &[
                (0.50, 0.0, 1.05, false),
                (0.61, 0.95, 0.96, true),
                (0.72, 1.90, 0.88, false),
                (0.82, 2.75, 0.78, true),
                (0.91, 3.55, 0.65, false),
            ];
            for &(y_frac, phase, scale, is_major) in bands {
                let base_y = rect.top() + h * y_frac;
                let mut pts = Vec::new();
                let mut x = rect.left();
                loop {
                    let u = ((x - rect.left()) / w.max(1.0)) * std::f32::consts::TAU;
                    let dy = (u * 1.15 + phase).sin() * amp * scale
                        + (u * 2.35 - phase * 0.6).cos() * (amp * 0.42 * scale);
                    pts.push(pos2(x, base_y + dy));
                    if x >= rect.right() {
                        break;
                    }
                    x = (x + step).min(rect.right());
                }
                shapes.push(Shape::line(pts, if is_major { major_st } else { minor_st }));
            }
            let origin = pos2(rect.right() - w * 0.13, rect.top() + h * 0.12);
            let ray_len = w.hypot(h) * 0.56;
            if p.motif == crate::theme::CanvasMotif::BeaconFresnel {
                for &(r, is_maj) in &[
                    (52.0_f32, true),
                    (98.0, true),
                    (154.0, false),
                    (222.0, true),
                    (304.0, false),
                ] {
                    shapes.push(Shape::circle_stroke(origin, r, if is_maj { major_st } else { minor_st }));
                }
                // 36-tick 10° engraved lighthouse compass bezel around r = 98..108
                for deg_i in 0..36 {
                    let rad = (deg_i as f32 * 10.0).to_radians();
                    let is_maj = deg_i % 3 == 0;
                    let r0 = 96.0_f32;
                    let r1 = if is_maj { 110.0 } else { 103.0 };
                    shapes.push(Shape::line_segment(
                        [
                            pos2(origin.x + rad.cos() * r0, origin.y + rad.sin() * r0),
                            pos2(origin.x + rad.cos() * r1, origin.y + rad.sin() * r1),
                        ],
                        if is_maj { focal_st } else { minor_st },
                    ));
                }
                for (i, deg) in [-172.0_f32, -156.0, -140.0, -124.0, -108.0, -92.0, -76.0].iter().enumerate() {
                    let rad = deg.to_radians();
                    let end = pos2(origin.x + rad.cos() * ray_len, origin.y - rad.sin() * ray_len);
                    shapes.push(Shape::line_segment([origin, end], if i % 2 == 0 { major_st } else { minor_st }));
                }
                if w >= 240.0 && h >= 140.0 {
                    push_draftr_studio_emblem(&mut shapes, pos2(rect.left() + 56.0, rect.bottom() - 56.0), 32.0, minor_st, focal_st);
                }
            } else {
                // WoodcutPress: Engraved rosette medallion + 11 sunburst/soundwave rays + letterpress registration frame + vermilion rule
                for &r in &[28.0_f32, 56.0, 96.0] {
                    shapes.push(Shape::circle_stroke(origin, r, major_st));
                }
                for i in 0..11 {
                    let deg = -176.0_f32 + i as f32 * 10.5;
                    let rad = deg.to_radians();
                    let end = pos2(origin.x + rad.cos() * ray_len, origin.y - rad.sin() * ray_len);
                    shapes.push(Shape::line_segment([origin, end], if i % 2 == 0 { major_st } else { minor_st }));
                }
                if w >= 120.0 && h >= 80.0 {
                    shapes.push(Shape::rect_stroke(
                        rect.shrink(8.0),
                        CornerRadius::same(2),
                        major_st,
                        StrokeKind::Inside,
                    ));
                    shapes.push(Shape::rect_stroke(
                        rect.shrink(12.5),
                        CornerRadius::same(2),
                        minor_st,
                        StrokeKind::Inside,
                    ));
                    if p.tactile_3d {
                        let rule_col = blend(p.bg, p.accent, 0.24);
                        shapes.push(Shape::line_segment(
                            [pos2(rect.left() + 20.0, rect.top() + 14.0), pos2(rect.left() + 20.0, rect.bottom() - 14.0)],
                            Stroke::new(1.1_f32, rule_col),
                        ));
                        push_draftr_studio_emblem(&mut shapes, pos2(rect.left() + 58.0, rect.bottom() - 56.0), 28.0, minor_st, focal_st);
                    }
                }
            }
            if w >= 72.0 && h >= 44.0 {
                let pad = 16.0_f32;
                for corner in [
                    pos2(rect.left() + pad, rect.top() + pad),
                    pos2(rect.right() - pad, rect.top() + pad),
                    pos2(rect.left() + pad, rect.bottom() - pad),
                    pos2(rect.right() - pad, rect.bottom() - pad),
                ] {
                    if p.tactile_3d {
                        push_reg_target(&mut shapes, corner, 4.0, focal_st);
                    } else {
                        let tick_col = blend(p.bg, base, (f32::from(major_w) * 1.85).min(56.0) / 255.0);
                        let tick_st = Stroke::new(1.0_f32, tick_col);
                        shapes.push(Shape::line_segment([pos2(corner.x - 3.5, corner.y), pos2(corner.x + 3.5, corner.y)], tick_st));
                        shapes.push(Shape::line_segment([pos2(corner.x, corner.y - 3.5), pos2(corner.x, corner.y + 3.5)], tick_st));
                    }
                }
            }
            if p.textured && !p.tactile_3d {
                shapes.push(grain_mesh(painter.ctx(), rect, p.dark));
            }
            painter.with_clip_rect(rect).extend(shapes);
            return;
        }
        crate::theme::CanvasMotif::DraftingGrid => {}
    }

    let minor = if p.tactile_3d { 24.0_f32 } else { 28.0_f32 };
    let major = minor * 4.0;
    let mut shapes = Vec::new();
    if p.tactile_3d {
        shapes.push(tactile_canvas_mesh(painter.ctx(), rect, p));
    }
    let mut major_xs = Vec::new();
    let mut major_ys = Vec::new();
    let mut x = (rect.left() / minor).ceil() * minor;
    while x < rect.right() {
        let is_major = ((x / major).round() * major - x).abs() < 0.5;
        if p.textured && is_major {
            major_xs.push(x);
        }
        shapes.push(Shape::line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            if is_major { major_st } else { minor_st },
        ));
        x += minor;
    }
    let mut y = (rect.top() / minor).ceil() * minor;
    while y < rect.bottom() {
        let is_major = ((y / major).round() * major - y).abs() < 0.5;
        if p.textured && is_major {
            major_ys.push(y);
        }
        shapes.push(Shape::line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            if is_major { major_st } else { minor_st },
        ));
        y += minor;
    }
    if p.tactile_3d {
        // Master Architect's CAD Title-Block Sheet on Ceramic Daylight
        let tick_st = focal_st;
        for &mx in &major_xs {
            for &my in &major_ys {
                shapes.push(Shape::line_segment([pos2(mx - 4.5, my), pos2(mx + 4.5, my)], tick_st));
                shapes.push(Shape::line_segment([pos2(mx, my - 4.5), pos2(mx, my + 4.5)], tick_st));
            }
        }
        let w = rect.width();
        let h = rect.height();
        if w >= 120.0 && h >= 80.0 {
            let sheet = rect.shrink(7.0);
            shapes.push(Shape::rect_stroke(sheet, CornerRadius::same(2), major_st, StrokeKind::Inside));
            // Upper-right 45° architect compass construction arcs & diagonal bisector
            let origin = pos2(sheet.right() - 12.0, sheet.top() + 12.0);
            for &(r, is_maj) in &[(84.0_f32, true), (148.0, false), (220.0, true)] {
                shapes.push(Shape::circle_stroke(origin, r, if is_maj { major_st } else { minor_st }));
            }
            let diag_len = 240.0_f32;
            shapes.push(Shape::line_segment(
                [origin, pos2(origin.x - diag_len * 0.707, origin.y + diag_len * 0.707)],
                major_st,
            ));
            // Lower-right architectural title-block schematic + Draftr voice-compass emblem
            if w >= 260.0 && h >= 160.0 {
                let tb = Rect::from_min_max(
                    pos2(sheet.right() - 168.0, sheet.bottom() - 64.0),
                    pos2(sheet.right() - 6.0, sheet.bottom() - 6.0),
                );
                shapes.push(Shape::rect_stroke(tb, CornerRadius::ZERO, major_st, StrokeKind::Inside));
                shapes.push(Shape::line_segment(
                    [pos2(tb.left(), tb.top() + 20.0), pos2(tb.right(), tb.top() + 20.0)],
                    minor_st,
                ));
                shapes.push(Shape::line_segment(
                    [pos2(tb.left() + 58.0, tb.top()), pos2(tb.left() + 58.0, tb.bottom())],
                    minor_st,
                ));
                push_draftr_studio_emblem(&mut shapes, pos2(tb.left() + 29.0, tb.center().y), 16.0, minor_st, focal_st);
            }
        }
        painter.with_clip_rect(rect).extend(shapes);
    } else {
        if p.textured {
            let tick_col = blend(p.bg, base, (f32::from(major_w) * 1.9).min(56.0) / 255.0);
            let tick_st = Stroke::new(1.0_f32, tick_col);
            for &mx in &major_xs {
                for &my in &major_ys {
                    shapes.push(Shape::line_segment([pos2(mx - 4.0, my), pos2(mx + 4.0, my)], tick_st));
                    shapes.push(Shape::line_segment([pos2(mx, my - 4.0), pos2(mx, my + 4.0)], tick_st));
                }
            }
            shapes.push(grain_mesh(painter.ctx(), rect, p.dark));
        }
        painter.extend(shapes);
    }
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

/// Lean typography scale shared across screens.
pub mod type_scale {
    pub const DISPLAY: f32 = 24.0;
    pub const BODY: f32 = 13.0;
    pub const CAPTION: f32 = 11.5;
    pub const MONO: f32 = 12.5;
}

/// Editorial serif display font (`Georgia` / `Cambria`), falling back cleanly to `humanist` in headless tests.
pub fn serif_font(ui: &Ui, size: f32) -> FontId {
    let has_serif = ui.fonts(|f| f.families().contains(&FontFamily::Name("serif".into())));
    let family = if has_serif { "serif" } else { "humanist" };
    FontId::new(size, FontFamily::Name(family.into()))
}

/// Unified editorial page title shared across screens.
pub fn page_title(ui: &mut Ui, p: &Palette, text: &str) {
    let size = if ui.available_width() < 520.0 {
        22.0
    } else {
        type_scale::DISPLAY
    };
    ui.label(RichText::new(text).font(serif_font(ui, size)).color(p.fg));
}

/// Editorial page title paired with an optional inline `(?)` tooltip icon.
pub fn page_title_with_help(ui: &mut Ui, p: &Palette, text: &str, help: Option<&str>) {
    let size = if ui.available_width() < 520.0 {
        22.0
    } else {
        type_scale::DISPLAY
    };
    text_with_help(ui, p, text, serif_font(ui, size), false, 8.0, help);
}

fn card_shadow(p: &Palette, blur: u8, offset_y: i8) -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, offset_y],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 72 } else { 22 }),
    }
}

pub(crate) fn dual_card_shadows(p: &Palette, rect: Rect, radius: CornerRadius) -> [Shape; 2] {
    if !rect.is_positive() || !rect.is_finite() {
        return [Shape::Noop, Shape::Noop];
    }
    let (key_col, ambient_col) = if p.dark {
        if p.tactile_3d {
            (Color32::from_black_alpha(116), Color32::from_black_alpha(152))
        } else {
            (Color32::from_black_alpha(96), Color32::from_black_alpha(124))
        }
    } else if p.tactile_3d {
        // Blind A/B Light preference: crisp architectural soft-lift shadow (never heavy/muddy on warm paper).
        (
            Color32::from_rgba_unmultiplied(p.fg.r(), p.fg.g(), p.fg.b(), 14),
            Color32::from_rgba_unmultiplied(p.fg.r(), p.fg.g(), p.fg.b(), 22),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(36, 26, 14, 30),
            Color32::from_rgba_unmultiplied(36, 26, 14, 42),
        )
    };
    let key = egui::epaint::Shadow {
        offset: [0, if p.dark { 3 } else { 2 }],
        blur: if p.dark { 8 } else { 5 },
        spread: 0,
        color: key_col,
    };
    let ambient = egui::epaint::Shadow {
        offset: [0, if p.tactile_3d { if p.dark { 14 } else { 5 } } else { 12 }],
        blur: if p.tactile_3d { if p.dark { 28 } else { 14 } } else { 26 },
        spread: 0,
        color: ambient_col,
    };
    [
        Shape::from(ambient.as_shape(rect, radius)),
        Shape::from(key.as_shape(rect, radius)),
    ]
}

/// 3D directional machined bevel for Tactile 3D Studio cards: full Machined 3D on Dark themes
/// (1618.1 Elo) and gentle Crisp Soft-Lift ivory rim on Light paper themes (1546.3 Elo).
fn card_3d_bevel_shapes(p: &Palette, rect: Rect, skip_top_span: Option<(f32, f32)>) -> Vec<Shape> {
    if !p.tactile_3d || !rect.is_positive() || !rect.is_finite() || rect.width() < 28.0 || rect.height() < 16.0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(4);
    let x0 = rect.left() + 11.0;
    let x1 = rect.right() - 11.0;
    if x1 <= x0 {
        return out;
    }
    let top_y = rect.top() + 1.5;
    let top_col = Color32::from_white_alpha(if p.dark { 38 } else { 185 });
    let top_st = Stroke::new(1.0_f32, top_col);
    if let Some((skip_l, skip_r)) = skip_top_span {
        if skip_l > x0 + 2.0 {
            out.push(Shape::line_segment([pos2(x0, top_y), pos2(skip_l.min(x1), top_y)], top_st));
        }
        if x1 > skip_r + 2.0 {
            out.push(Shape::line_segment([pos2(skip_r.max(x0), top_y), pos2(x1, top_y)], top_st));
        }
    } else {
        out.push(Shape::line_segment([pos2(x0, top_y), pos2(x1, top_y)], top_st));
    }
    let bot_y = rect.bottom() - 1.5;
    let bot_col = Color32::from_black_alpha(if p.dark { 84 } else { 10 });
    out.push(Shape::line_segment([pos2(x0, bot_y), pos2(x1, bot_y)], Stroke::new(1.0_f32, bot_col)));
    out
}

fn corner_chord_trim(dist_from_edge: f32, radius: f32) -> f32 {
    if dist_from_edge >= radius {
        return 0.0;
    }
    let d = radius - dist_from_edge.max(0.0);
    radius - (radius * radius - d * d).max(0.0).sqrt()
}

fn drafting_grid_shapes(rect: Rect, p: &Palette) -> Vec<Shape> {
    let flat = matches!(p.motif, crate::theme::CanvasMotif::DeckArcs | crate::theme::CanvasMotif::Plain);
    if flat || rect.width() <= 6.0 || rect.height() <= 6.0 {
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

/// On-brand Draftr Hero Console craft (#1 overall blind A/B trait, 1640.9 Elo / 33W-8L):
/// internal 24px architectural micro-grid + right-bezel sweeping `D`-compass arcs on the primary
/// Hero Recording Deck only, keeping ordinary secondary cards clean and uncluttered.
fn tactile_card_craft_shapes(p: &Palette, rect: Rect, is_hero: bool) -> Vec<Shape> {
    if !is_hero || !p.tactile_3d || !rect.is_positive() || !rect.is_finite() || rect.width() < 260.0 || rect.height() < 56.0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(28);
    let comp = p.card_composite_bg();
    let tick_col = blend(comp, p.accent, if p.dark { 0.30 } else { 0.22 });
    let tick_st = Stroke::new(1.0_f32, tick_col);
    let ins = 6.5_f32;
    let arm = 6.0_f32;
    for (cx, cy, dx, dy) in [
        (rect.left() + ins, rect.top() + ins, arm, arm),
        (rect.right() - ins, rect.top() + ins, -arm, arm),
        (rect.left() + ins, rect.bottom() - ins, arm, -arm),
        (rect.right() - ins, rect.bottom() - ins, -arm, -arm),
    ] {
        out.push(Shape::line_segment([pos2(cx, cy), pos2(cx + dx, cy)], tick_st));
        out.push(Shape::line_segment([pos2(cx, cy), pos2(cx, cy + dy)], tick_st));
    }
    // Whisper-subtle internal 24px architectural micro-grid + right-bezel D-compass arcs
    let grid_col = blend(comp, p.accent, if p.dark { 0.07 } else { 0.055 });
    let grid_st = Stroke::new(0.8_f32, grid_col);
    let step = 24.0_f32;
    let radius = 12.0_f32;
    let mut x = rect.left() + step;
    while x < rect.right() {
        let edge_d = (x - rect.left()).min(rect.right() - x);
        let trim = corner_chord_trim(edge_d, radius).max(3.0);
        if rect.top() + trim < rect.bottom() - trim {
            out.push(Shape::line_segment(
                [pos2(x, rect.top() + trim), pos2(x, rect.bottom() - trim)],
                grid_st,
            ));
        }
        x += step;
    }
    let mut y = rect.top() + step;
    while y < rect.bottom() {
        let edge_d = (y - rect.top()).min(rect.bottom() - y);
        let trim = corner_chord_trim(edge_d, radius).max(3.0);
        if rect.left() + trim < rect.right() - trim {
            out.push(Shape::line_segment(
                [pos2(rect.left() + trim, y), pos2(rect.right() - trim, y)],
                grid_st,
            ));
        }
        y += step;
    }
    let arc_st = Stroke::new(1.05_f32, blend(comp, p.accent, if p.dark { 0.16 } else { 0.12 }));
    let ac = pos2(rect.right() - 26.0, rect.center().y);
    let max_r = (rect.height() * 0.44).clamp(18.0, 56.0);
    for &frac in &[0.62_f32, 0.96] {
        let r = max_r * frac;
        let mut pts = Vec::with_capacity(19);
        for i in 0..=18 {
            let deg = 110.0_f32 + (i as f32 / 18.0) * 140.0;
            let rad = deg.to_radians();
            let pt = pos2(ac.x + rad.cos() * r, ac.y + rad.sin() * r);
            if rect.shrink(4.0).contains(pt) {
                pts.push(pt);
            }
        }
        if pts.len() >= 2 {
            out.push(Shape::line(pts, arc_st));
        }
    }
    out
}

fn card_surface_base(
    ctx: &egui::Context,
    p: &Palette,
    rect: Rect,
    fill: Color32,
    classic_blur: u8,
    classic_offset_y: i8,
) -> Vec<Shape> {
    if p.textured {
        let [ambient_sh, key_sh] = dual_card_shadows(p, rect, CornerRadius::same(12));
        let grain = if p.tactile_3d {
            tactile_rounded_card_grain_mesh(ctx, rect.shrink(1.0), 11.0, p)
        } else {
            rounded_rect_grain_mesh(ctx, rect.shrink(1.0), 11.0, p.dark)
        };
        vec![
            ambient_sh,
            key_sh,
            Shape::rect_filled(rect, CornerRadius::same(12), fill),
            grain,
        ]
    } else {
        vec![
            Shape::from(card_shadow(p, classic_blur, classic_offset_y).as_shape(rect, CornerRadius::same(12))),
            Shape::rect_filled(rect, CornerRadius::same(12), fill),
        ]
    }
}

/// Tactile single-card hero frame with soft elevation shadow, subtle inner rim, and optional
/// architectural blueprint grid when the active theme has no background grid.
pub fn machined_bezel_frame(
    ui: &mut Ui,
    p: &Palette,
    focused: bool,
    grid_bg: bool,
    margin: Margin,
    add: impl FnOnce(&mut Ui),
) -> Rect {
    let bg_idx = ui.painter().add(Shape::Noop);
    let content_w = (ui.available_width() - (margin.left + margin.right) as f32).max(80.0);
    let inner = Frame::default()
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(content_w);
            ui.set_max_width(content_w);
            add(ui);
        });
    let card_rect = inner.response.rect;
    let inner_stroke = if focused { p.accent } else { p.line_soft() };

    let mut shapes = Vec::new();
    let mut over_ephemera = Vec::new();
    if p.motif == crate::theme::CanvasMotif::LiquidLightShow {
        let seed = ui.next_auto_id().value().wrapping_add(1);
        let (behind, over) = prism_card_ephemera(card_rect, seed, true);
        shapes.extend(behind);
        over_ephemera = over;
    }
    shapes.extend(card_surface_base(ui.ctx(), p, card_rect, p.hero_fill(), 14, 5));
    if p.grid.is_none() && grid_bg {
        shapes.extend(drafting_grid_shapes(card_rect, p));
    }
    if p.tactile_3d {
        shapes.extend(tactile_card_craft_shapes(p, card_rect, true));
        shapes.extend(card_3d_bevel_shapes(p, card_rect, None));
    } else if !p.textured {
        shapes.push(Shape::rect_stroke(
            card_rect.shrink(1.0),
            CornerRadius::same(11),
            Stroke::new(1.0_f32, Color32::from_white_alpha(if p.dark { 10 } else { 110 })),
            StrokeKind::Inside,
        ));
    }
    shapes.push(Shape::rect_stroke(
        card_rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, inner_stroke),
        StrokeKind::Inside,
    ));
    shapes.extend(over_ephemera);
    ui.painter().set(bg_idx, Shape::Vec(shapes));
    card_rect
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
    let mut shapes = Vec::new();
    let mut over_ephemera = Vec::new();
    if p.motif == crate::theme::CanvasMotif::LiquidLightShow {
        let seed = ui.next_auto_id().value().wrapping_add(2);
        let (behind, over) = prism_card_ephemera(rect, seed, false);
        shapes.extend(behind);
        over_ephemera = over;
    }
    shapes.extend(card_surface_base(ui.ctx(), p, rect, p.card_fill(), 14, 5));
    if p.tactile_3d {
        shapes.extend(tactile_card_craft_shapes(p, rect, false));
        shapes.extend(card_3d_bevel_shapes(p, rect, None));
    } else if !p.textured {
        shapes.push(Shape::rect_stroke(
            rect.shrink(1.0),
            CornerRadius::same(11),
            Stroke::new(1.0_f32, Color32::from_white_alpha(if p.dark { 9 } else { 100 })),
            StrokeKind::Inside,
        ));
    }
    shapes.push(Shape::rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    ));
    shapes.extend(over_ephemera);
    ui.painter().set(bg_idx, Shape::Vec(shapes));
    rect
}

/// Circular machined hardware record puck (`54×54`) with recessed outer ring, solid core disc,
/// centered mic/stop glyph, and instant keyboard focus ring.
pub fn puck_record_btn(ui: &mut Ui, p: &Palette, recording: bool, enabled: bool) -> Response {
    let size = 54.0_f32;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(size, size), sense);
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
    let moat_fill = if p.tactile_3d { p.nav } else { p.bg };
    if p.tactile_3d {
        // Subtle outer ambient ground shadow + recessed bezel well
        painter.circle_filled(
            c + vec2(0.0, 2.0),
            outer_r,
            Color32::from_black_alpha(if p.dark { 84 } else { 24 }),
        );
    }
    painter.circle(c, outer_r, moat_fill, Stroke::new(2.0_f32, ring_col));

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
        p.rec_fg()
    } else {
        p.accent_fg
    };
    let pressed = resp.is_pointer_button_down_on() && enabled;
    let core_r = if pressed { 18.0 } else { 19.0 };
    if p.tactile_3d && enabled && !pressed {
        painter.circle_filled(
            c + vec2(0.0, 2.0),
            core_r,
            Color32::from_black_alpha(if p.dark { 96 } else { 42 }),
        );
    }
    painter.circle_filled(c, core_r, core_fill);
    if p.tactile_3d && enabled {
        // Upper hemisphere specular catch-light arc on the hardware record puck
        let arc_pts: Vec<Pos2> = (0..=10)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 - 0.72 + (i as f32 / 10.0) * 1.44;
                pos2(c.x + a.cos() * (core_r - 1.5), c.y + a.sin() * (core_r - 1.5))
            })
            .collect();
        painter.add(Shape::line(
            arc_pts,
            Stroke::new(1.2_f32, Color32::from_white_alpha(if p.dark { 78 } else { 115 })),
        ));
    }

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
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            enabled,
            if recording { "Finish recording" } else { "Start voice test on Home" },
        )
    });
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    } else {
        resp.flags
            .remove(egui::response::Flags::ENABLED | egui::response::Flags::HOVERED);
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnDepth {
    Primary,
    Raised,
    Flat,
}

#[allow(clippy::too_many_arguments)]
fn themed_btn(
    ui: &mut Ui,
    p: &Palette,
    text: RichText,
    fill: Color32,
    stroke: Stroke,
    min_h: f32,
    enabled: bool,
    depth: BtnDepth,
) -> Response {
    let shadow_idx = ui.painter().add(Shape::Noop);
    let b = egui::Button::new(text)
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .min_size(vec2(0.0, min_h));
    let resp = if enabled {
        ui.add(b)
    } else {
        add_disabled_btn(ui, b)
    };
    if p.tactile_3d && enabled && depth != BtnDepth::Flat && resp.rect.width() >= 18.0 {
        let r = resp.rect;
        if !resp.is_pointer_button_down_on() {
            let sh = egui::epaint::Shadow {
                offset: [0, if p.dark { 2 } else { 1 }],
                blur: if p.dark { 4 } else { 3 },
                spread: 0,
                color: Color32::from_black_alpha(if p.dark { 82 } else { 14 }),
            };
            ui.painter().set(shadow_idx, Shape::from(sh.as_shape(r, CornerRadius::same(8))));
        }
        let spec_alpha = match (depth, p.dark) {
            (BtnDepth::Primary, _) => 76,
            (BtnDepth::Raised, true) => 36,
            (BtnDepth::Raised, false) => 205,
            (BtnDepth::Flat, _) => 0,
        };
        if spec_alpha > 0 {
            ui.painter().line_segment(
                [pos2(r.left() + 7.0, r.top() + 1.0), pos2(r.right() - 7.0, r.top() + 1.0)],
                Stroke::new(1.0_f32, Color32::from_white_alpha(spec_alpha)),
            );
            ui.painter().line_segment(
                [pos2(r.left() + 7.0, r.bottom() - 1.0), pos2(r.right() - 7.0, r.bottom() - 1.0)],
                Stroke::new(1.0_f32, Color32::from_black_alpha(if p.dark { 62 } else { 22 })),
            );
        }
    }
    resp
}

pub fn primary_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let (fg, fill, stroke) = if enabled {
        (p.accent_fg, p.accent, Stroke::NONE)
    } else {
        (p.disabled_btn_fg(), p.disabled_btn_fill(), Stroke::new(1.0_f32, p.line_soft()))
    };
    themed_btn(
        ui,
        p,
        RichText::new(text).size(13.5).strong().color(fg),
        fill,
        stroke,
        34.0,
        enabled,
        BtnDepth::Primary,
    )
}

pub fn secondary_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let (fg, fill, stroke) = if enabled {
        (p.fg, p.surface, Stroke::new(1.0_f32, p.line))
    } else {
        (p.disabled_btn_fg(), p.disabled_btn_fill(), Stroke::new(1.0_f32, p.line_soft()))
    };
    themed_btn(
        ui,
        p,
        RichText::new(text).size(13.0).color(fg),
        fill,
        stroke,
        32.0,
        enabled,
        BtnDepth::Raised,
    )
}

pub fn ghost_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let fg = if enabled { p.muted } else { p.disabled_btn_fg() };
    themed_btn(
        ui,
        p,
        RichText::new(text).size(13.0).color(fg),
        Color32::TRANSPARENT,
        Stroke::NONE,
        32.0,
        enabled,
        BtnDepth::Flat,
    )
}

pub fn danger_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let (fg, fill, stroke) = if enabled {
        let (fg, fill) = p.danger_btn_colors();
        (fg, fill, Stroke::new(1.0_f32, p.rec.gamma_multiply(0.6)))
    } else {
        (p.disabled_btn_fg(), p.disabled_btn_fill(), Stroke::new(1.0_f32, p.line_soft()))
    };
    themed_btn(
        ui,
        p,
        RichText::new(text).size(13.0).color(fg),
        fill,
        stroke,
        32.0,
        enabled,
        BtnDepth::Raised,
    )
}

pub(crate) fn icon_action_btn_colors(
    p: &Palette,
    hovered: bool,
    enabled: bool,
) -> (Color32, Color32, Stroke) {
    if !enabled {
        return (
            p.disabled_btn_fg(),
            p.disabled_btn_fill(),
            Stroke::new(1.0_f32, p.line_soft()),
        );
    }
    let fill = if hovered { p.surface2 } else { p.surface };
    let fg_cand = if hovered { p.fg } else { p.muted };
    let fg = Palette::ensure_text_aa(fg_cand, fill, p.fg);
    let stroke = Stroke::new(1.0_f32, if hovered { p.accent } else { p.line });
    (fg, fill, stroke)
}

pub(crate) fn icon_toggle_btn_colors(
    p: &Palette,
    selected: bool,
    hovered: bool,
) -> (Color32, Color32, Stroke) {
    let fill = if selected {
        blend(p.surface, p.accent, if p.dark { 0.24 } else { 0.16 })
    } else if hovered {
        p.surface2
    } else {
        p.surface
    };
    let fg_cand = if selected || hovered { p.fg } else { p.muted };
    let fg = Palette::ensure_text_aa(fg_cand, fill, p.fg);
    let stroke = if selected {
        Stroke::new(1.4_f32, p.accent)
    } else if hovered {
        Stroke::new(1.0_f32, p.accent.gamma_multiply(0.75))
    } else {
        Stroke::new(1.0_f32, p.line)
    };
    (fg, fill, stroke)
}

/// Square vector-icon button supporting active/selected state, tooltip, and accessible label.
pub fn icon_toggle_btn(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
    size: Vec2,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let hovered = resp.hovered();
    let (fg, fill, stroke) = icon_toggle_btn_colors(p, selected, hovered);
    let painter = ui.painter();
    if p.tactile_3d && !resp.is_pointer_button_down_on() {
        painter.rect_filled(
            rect.translate(vec2(0.0, 1.5)),
            CornerRadius::same(7),
            Color32::from_black_alpha(if p.dark { 72 } else { 24 }),
        );
    }
    painter.rect_filled(rect, CornerRadius::same(7), fill);
    if p.tactile_3d && rect.width() >= 14.0 {
        painter.line_segment(
            [pos2(rect.left() + 5.0, rect.top() + 1.5), pos2(rect.right() - 5.0, rect.top() + 1.5)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(if p.dark { 34 } else { 195 })),
        );
    }
    painter.rect_stroke(rect, CornerRadius::same(7), stroke, StrokeKind::Inside);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(8),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    draw_icon(painter, rect.shrink((size.x.min(size.y) * 0.2).max(4.5)), icon, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// Compact square vector-icon action button with tooltip and accessible label.
pub fn icon_action_btn(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    enabled: bool,
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(28.0, 28.0), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let hovered = enabled && resp.hovered();
    let (fg, fill, stroke) = icon_action_btn_colors(p, hovered, enabled);
    let painter = ui.painter();
    if p.tactile_3d && enabled && !resp.is_pointer_button_down_on() {
        painter.rect_filled(
            rect.translate(vec2(0.0, 1.5)),
            CornerRadius::same(7),
            Color32::from_black_alpha(if p.dark { 72 } else { 24 }),
        );
    }
    painter.rect_filled(rect, CornerRadius::same(7), fill);
    if p.tactile_3d && enabled && rect.width() >= 14.0 {
        painter.line_segment(
            [pos2(rect.left() + 5.0, rect.top() + 1.5), pos2(rect.right() - 5.0, rect.top() + 1.5)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(if p.dark { 34 } else { 195 })),
        );
    }
    painter.rect_stroke(rect, CornerRadius::same(7), stroke, StrokeKind::Inside);
    if enabled && resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(8),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    draw_icon(painter, rect.shrink(6.0), icon, fg);
    if enabled {
        resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label);
    } else {
        resp.flags
            .remove(egui::response::Flags::ENABLED | egui::response::Flags::HOVERED);
        resp = resp.on_disabled_hover_text(label);
    }
    resp
}

pub(crate) fn report_icon_btn_colors(
    p: &Palette,
    card_bg: Color32,
    hovered: bool,
) -> (Color32, Color32, Stroke) {
    if hovered {
        let fill = blend(card_bg, p.amber, if p.dark { 0.16 } else { 0.10 });
        let fg = Palette::ensure_text_aa(p.amber, fill, p.fg);
        let border = blend(p.line, p.amber, 0.75);
        (fg, fill, Stroke::new(1.25_f32, border))
    } else {
        let fill = card_bg;
        let fg = Palette::ensure_text_aa(p.muted, fill, p.fg);
        (fg, fill, Stroke::new(1.0_f32, p.line_soft()))
    }
}

/// Compact square "Report a problem" vector-icon button (Speech Bubble + `!`) with amber hover
/// highlight, `"Report a problem"` tooltip, and explicit Windows UIA / AccessKit button label.
pub fn report_icon_btn(
    ui: &mut Ui,
    p: &Palette,
    card_bg: Color32,
    a11y_label: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, a11y_label));
    let hovered = resp.hovered() || resp.has_focus();
    let (fg, fill, stroke) = report_icon_btn_colors(p, card_bg, hovered);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(7), fill);
    painter.rect_stroke(rect, CornerRadius::same(7), stroke, StrokeKind::Inside);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(8),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    draw_icon(painter, rect.shrink(6.0), Icon::ReportIssue, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Report a problem")
}

pub(crate) fn badge_colors(
    p: &Palette,
    tint: Option<Color32>,
    hovered: bool,
) -> (Color32, Color32, Stroke) {
    let fill_alpha = if p.dark { 0.14 } else { 0.07 };
    let base_fill = tint.map_or(p.surface2, |c| blend(p.surface, c, fill_alpha));
    let base_fg = Palette::ensure_text_aa(tint.unwrap_or(p.muted), base_fill, p.fg);
    let base_stroke = tint.map_or(p.line, |c| blend(p.line, c, 0.45));
    if hovered {
        let target = tint.unwrap_or(p.accent);
        let fill = blend(base_fill, target, if p.dark { 0.08 } else { 0.06 });
        let fg_cand = if tint.is_none() {
            p.fg
        } else {
            blend(base_fg, p.fg, 0.20)
        };
        let fg = Palette::ensure_text_aa(fg_cand, fill, p.fg);
        let stroke = blend(base_stroke, target, 0.85);
        (fg, fill, Stroke::new(1.25_f32, stroke))
    } else {
        (base_fg, base_fill, Stroke::new(1.0_f32, base_stroke))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BadgeMode {
    Static,
    HoverHelp,
    Clickable,
}

fn badge_inner(
    ui: &mut Ui,
    p: &Palette,
    text: &str,
    tint: Option<Color32>,
    mode: BadgeMode,
) -> Response {
    let font = FontId::new(11.5, FontFamily::Name("semibold".into()));
    let probe_galley = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font.clone(), p.muted));
    let desired = vec2(probe_galley.size().x + 18.0, (probe_galley.size().y + 6.0).max(20.0));
    let sense = if mode == BadgeMode::Clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(desired, sense);
    if mode == BadgeMode::Clickable {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    }
    let hovered = mode != BadgeMode::Static && resp.hovered();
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
    if mode == BadgeMode::Clickable && resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(99),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    match mode {
        BadgeMode::Static => {}
        BadgeMode::HoverHelp => {
            resp = resp.on_hover_cursor(egui::CursorIcon::Help);
        }
        BadgeMode::Clickable => {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    resp
}

// A keyboard dispatch is not a receipt. An interrupted paste can also have
// different wording in memory and in the last durable History entry.
pub(super) fn needs_delivery_check(outcome: &str) -> bool {
    let status = outcome.trim();
    status.eq_ignore_ascii_case("text sent")
        || status.eq_ignore_ascii_case("sent to Windows · paste not confirmed")
        || status.eq_ignore_ascii_case("saved · delivery not confirmed")
}

pub(super) const CHECK_THE_APP: &str = "Check the original app before pasting.";

pub(super) fn delivery_hint(ui: &mut Ui, p: &Palette, outcome: &str) {
    if needs_delivery_check(outcome) {
        ui.add(
            egui::Label::new(
                egui::RichText::new(CHECK_THE_APP)
                    .size(13.0)
                    .color(p.amber),
            )
            .wrap(),
        );
    }
}

pub fn badge(ui: &mut Ui, p: &Palette, text: &str, tint: Option<Color32>) -> Response {
    badge_inner(ui, p, text, tint, BadgeMode::Static)
}

/// Pill badge with subtle hover affordance (`CursorIcon::Help` and accent-shifted border)
/// for attaching `.on_hover_ui(...)` explanations without changing resting badge styling.
pub fn hoverable_badge(ui: &mut Ui, p: &Palette, text: &str, tint: Option<Color32>) -> Response {
    badge_inner(ui, p, text, tint, BadgeMode::HoverHelp)
}

/// Interactive pill badge (`Sense::click()`, `CursorIcon::PointingHand`) for clickable
/// jump links and drill-down badges.
pub fn clickable_badge(ui: &mut Ui, p: &Palette, text: &str, tint: Option<Color32>) -> Response {
    badge_inner(ui, p, text, tint, BadgeMode::Clickable)
}

/// Shared tinted status/undo banner enforcing WCAG AA text contrast across all 18 themes.
#[allow(clippy::too_many_arguments)]
pub fn tinted_action_banner(
    ui: &mut Ui,
    p: &Palette,
    tone: Color32,
    corner_radius: CornerRadius,
    inner_margin: Margin,
    message: &str,
    bold_msg: bool,
    has_actions: bool,
    mut add_actions: impl FnMut(&mut Ui, bool),
) {
    let fill = blend(p.surface, tone, if p.dark { 0.12 } else { 0.08 });
    let msg_col = Palette::ensure_text_aa(tone, fill, p.fg);
    Frame::default()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, blend(p.surface, tone, 0.55)))
        .corner_radius(corner_radius)
        .inner_margin(inner_margin)
        .show(ui, |ui| {
            let inner_w = ui.available_width();
            ui.set_width(inner_w);
            let mut text = RichText::new(message).size(12.5).color(msg_col);
            if bold_msg {
                text = text.strong();
            }
            if has_actions && inner_w >= 340.0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    add_actions(ui, true);
                    ui.add_space(8.0);
                    let text_w = ui.available_width().max(110.0);
                    ui.allocate_ui_with_layout(
                        vec2(text_w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(text_w);
                            ui.set_max_width(text_w);
                            ui.add(egui::Label::new(text).wrap());
                        },
                    );
                });
            } else if has_actions {
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    add_actions(ui, false);
                });
            } else {
                ui.add(egui::Label::new(text).wrap());
            }
        });
}

/// Interactive pill chip with a leading vector icon and trailing chevron, clamped cleanly
/// to `max_width` so status-style links (e.g. active AI model) look unmistakably clickable.
pub fn clickable_dropdown_chip(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    text: &str,
    max_width: f32,
) -> Response {
    let font = FontId::new(11.8, FontFamily::Name("semibold".into()));
    let pad_l = 9.0_f32;
    let icon_sz = 13.0_f32;
    let gap_l = 6.0_f32;
    let gap_r = 5.0_f32;
    let chev_sz = 10.0_f32;
    let pad_r = 8.0_f32;
    let chrome_w = pad_l + icon_sz + gap_l + gap_r + chev_sz + pad_r;
    let cap_w = max_width.max(chrome_w);
    let max_text_w = (cap_w - chrome_w).max(0.0);
    let galley = layout_clipped_legend(ui.painter(), text, font, p.fg, max_text_w);
    let chip_w = (chrome_w + galley.size().x).min(cap_w);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(chip_w, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let hovered = resp.hovered();
    let fill = if hovered { p.surface2 } else { p.surface };
    let stroke_col = if hovered { p.accent } else { p.line_soft() };
    let icon_col = if hovered { p.accent } else { p.muted };
    let chev_col = if hovered { p.fg } else { p.muted };
    let painter = ui.painter();
    if p.tactile_3d && !resp.is_pointer_button_down_on() {
        painter.rect_filled(
            rect.translate(vec2(0.0, 1.0)),
            CornerRadius::same(99),
            Color32::from_black_alpha(if p.dark { 64 } else { 20 }),
        );
    }
    painter.rect(
        rect,
        CornerRadius::same(99),
        fill,
        Stroke::new(1.0_f32, stroke_col),
        StrokeKind::Inside,
    );
    if p.tactile_3d && rect.width() >= 24.0 {
        painter.line_segment(
            [pos2(rect.left() + 10.0, rect.top() + 1.0), pos2(rect.right() - 10.0, rect.top() + 1.0)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(if p.dark { 30 } else { 180 })),
        );
    }
    let icon_rect = Rect::from_center_size(
        pos2(rect.left() + pad_l + icon_sz * 0.5, rect.center().y),
        vec2(icon_sz, icon_sz),
    );
    draw_icon(painter, icon_rect, icon, icon_col);
    let text_clip = Rect::from_min_max(
        pos2(rect.left() + pad_l + icon_sz + gap_l, rect.top()),
        pos2((rect.right() - pad_r - chev_sz - gap_r).max(rect.left() + pad_l + icon_sz + gap_l), rect.bottom()),
    );
    painter.with_clip_rect(text_clip).galley(
        pos2(
            text_clip.left(),
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        p.fg,
    );
    let chev_rect = Rect::from_center_size(
        pos2(rect.right() - pad_r - chev_sz * 0.5, rect.center().y),
        vec2(chev_sz, chev_sz),
    );
    draw_icon(painter, chev_rect, Icon::ChevronDown, chev_col);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(99),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    resp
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
    pill_toggle_labeled(ui, p, value, "")
}

/// Tactile Studio LED Keycap switch (`42 × 20 px` housing inside a `42 × 24 px` hit target)
/// with an explicit accessibility label exposed via `WidgetInfo`.
pub fn pill_toggle_labeled(ui: &mut Ui, p: &Palette, value: &mut bool, label: &str) -> Response {
    let desired = vec2(TOGGLE_WIDTH, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    let enabled = ui.is_enabled();
    if enabled && resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *value, label));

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
    /// Optional `(?)` hover tooltip displayed directly beside the card title.
    pub help: Option<&'a str>,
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
    let painter = ui.painter();
    let mut shapes = Vec::new();
    let mut over_ephemera = Vec::new();
    if p.motif == crate::theme::CanvasMotif::LiquidLightShow {
        let (behind, over) = prism_card_ephemera(rect, stable_title_seed(cfg.title), true);
        shapes.extend(behind);
        over_ephemera = over;
    }
    shapes.extend(card_surface_base(ui.ctx(), p, rect, p.card_fill(), 10, 4));
    if p.tactile_3d {
        shapes.extend(tactile_card_craft_shapes(p, rect, false));
    }
    shapes.push(Shape::rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    ));
    shapes.extend(over_ephemera);
    painter.set(bg_idx, Shape::Vec(shapes));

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

    let help_tip = cfg.help.map(str::trim).filter(|s| !s.is_empty());
    let help_w = if help_tip.is_some() { 20.0_f32 } else { 0.0_f32 };
    let help_id = ui.id().with(("frame_help", cfg.title));
    let prev_help_hovered = help_tip.is_some()
        && ui.ctx().data(|d| d.get_temp::<bool>(help_id).unwrap_or(false));

    let (title_font, title_col) = if cfg.compact {
        (FontId::new(11.0, FontFamily::Name("semibold".into())), p.muted)
    } else {
        (FontId::new(15.5, FontFamily::Name("humanist".into())), p.fg)
    };
    let full_title_budget = (right_limit - pad_x - help_w - (cursor_x + lead_w)).max(24.0);
    let badge_reserve = total_badges_w.min((full_title_budget - 72.0).max(0.0));
    let max_title_w = (full_title_budget - badge_reserve).max(24.0);
    let galley = layout_clipped_legend(painter, cfg.title, title_font, title_col, max_title_w);
    let title_w = galley.size().x;
    let title_h = galley.size().y;

    let mask_right = (cursor_x + lead_w + title_w + help_w + pad_x).min(right_limit);
    let mask_w = (mask_right - mask_left).max(0.0);
    let half_h = (title_h * 0.56)
        .max(min_half_h)
        .max(if help_tip.is_some() { 8.5 } else { 7.0 });

    if p.tactile_3d {
        // Erase strictly the 1px top border behind the inline legend using vellum composite bg.
        let seam_mask = Rect::from_min_size(pos2(mask_left, rect.top() - 0.5), vec2(mask_w, 2.0));
        painter.rect_filled(seam_mask, CornerRadius::ZERO, p.card_composite_bg());
    } else if p.grid.is_some() {
        // Erase only the 1px top border behind the inline title so the legacy semi-opaque grid stays intact.
        let seam_col = blend(p.bg, p.card_composite_bg(), 0.5);
        let seam_mask = Rect::from_min_size(pos2(mask_left, rect.top() - 0.75), vec2(mask_w, 2.5));
        painter.rect_filled(seam_mask, CornerRadius::ZERO, seam_col);
    } else {
        // Two-tone mask: top half matches page bg, bottom half matches opaque card surface.
        let top_mask = Rect::from_min_size(pos2(mask_left, rect.top() - half_h), vec2(mask_w, half_h));
        let bot_mask = Rect::from_min_size(pos2(mask_left, rect.top()), vec2(mask_w, half_h));
        painter.rect_filled(top_mask, CornerRadius::ZERO, p.bg);
        painter.rect_filled(bot_mask, CornerRadius::ZERO, p.surface);
    }
    if p.tactile_3d {
        for sh in card_3d_bevel_shapes(p, rect, Some((mask_left, mask_right))) {
            painter.add(sh);
        }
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

    let help_rect = if help_tip.is_some() {
        let help_cx = (cursor_x + title_w + 11.0).min(right_limit - 8.0);
        let hr = Rect::from_center_size(pos2(help_cx, rect.top()), vec2(20.0, 20.0));
        paint_help_circle(painter, hr.center(), 6.8, p, prev_help_hovered);
        Some(hr)
    } else {
        None
    };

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

    if let (Some(tip), Some(hr)) = (help_tip, help_rect) {
        let resp = ui
            .interact(hr, help_id, Sense::hover())
            .on_hover_cursor(egui::CursorIcon::Help)
            .on_hover_ui(|ui| {
                ui.set_max_width(280.0);
                ui.add(egui::Label::new(RichText::new(tip).size(12.2).color(p.fg)).wrap());
            });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, tip));
        let hovered = resp.hovered();
        if hovered != prev_help_hovered {
            ui.ctx().request_repaint();
        }
        ui.ctx().data_mut(|d| d.insert_temp(help_id, hovered));
    }

    let legend_rect = Rect::from_min_max(
        pos2(mask_left, rect.top() - half_h),
        pos2(mask_right, rect.top() + half_h),
    );
    (rect, legend_rect, badge_rects)
}

fn frame_titled_inner(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    badge: Option<(&str, Option<Color32>)>,
    help: Option<&str>,
    focused: bool,
    add: impl FnOnce(&mut Ui),
) {
    let badge_arr = badge.map(|(text, tint)| [LegendBadge { text, tint }]);
    let cfg = TitledFrame {
        title,
        lead: LegendLead::None,
        badges: badge_arr.as_ref().map_or(&[], |a| a.as_slice()),
        focused,
        compact: false,
        width: None,
        margin: None,
        help,
    };
    frame_titled_ext(ui, p, &cfg, add);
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
    frame_titled_inner(ui, p, title, badge_text.map(|t| (t, None)), None, focused, add);
}

/// Bordered card with an inline `(?)` hover tooltip beside the top-border title.
pub fn frame_titled_help(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    badge_text: Option<&str>,
    help: Option<&str>,
    focused: bool,
    add: impl FnOnce(&mut Ui),
) {
    frame_titled_inner(ui, p, title, badge_text.map(|t| (t, None)), help, focused, add);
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
    frame_titled_inner(ui, p, title, Some((badge_text, badge_tint)), None, focused, add);
}

/// Bordered card with an inline `(?)` hover tooltip beside the title and a tinted top-border badge.
#[allow(clippy::too_many_arguments)]
pub fn frame_titled_badge_help(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    badge_text: &str,
    badge_tint: Option<Color32>,
    help: Option<&str>,
    focused: bool,
    add: impl FnOnce(&mut Ui),
) {
    frame_titled_inner(ui, p, title, Some((badge_text, badge_tint)), help, focused, add);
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
        help: None,
    };
    // Register the header toggle in egui's focus order before rendering body controls so Tab lands
    // directly on the header disclosure button instead of traversing body widgets first.
    ui.ctx()
        .memory_mut(|m| m.interested_in_focus(toggle_id, ui.layer_id()));
    let (_card_rect, legend_rect) = frame_titled_ext(ui, p, &cfg, |ui| add(ui, is_open));
    let hit = legend_rect.expand2(vec2(4.0, 2.0));
    let resp = ui
        .interact(hit, toggle_id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if is_open { "Collapse section" } else { "Expand section" });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    if resp.has_focus() {
        ui.painter().rect_stroke(
            hit,
            CornerRadius::same(4),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }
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

/// Visual token inside a single keyboard/mouse keycap outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeycapToken {
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Win,
    Text(String),
}

impl KeycapToken {
    fn is_icon(&self) -> bool {
        !matches!(self, Self::Text(_))
    }
}

/// Segment of a parsed shortcut display sequence: either a keycap or a muted plain-text word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeycapSegment {
    Prefix(String),
    Key(KeycapToken),
}

/// Sizing and spacing preset for Wispr Flow-style individual keycap sequences.
#[derive(Clone, Copy, Debug)]
pub struct KeycapStyle {
    pub cap_h: f32,
    pub font_size: f32,
    pub cap_gap: f32,
    pub pad_x: f32,
    pub radius: u8,
}

impl KeycapStyle {
    pub const MINI: Self = Self {
        cap_h: 18.0,
        font_size: 10.5,
        cap_gap: 3.5,
        pad_x: 5.5,
        radius: 4,
    };
    pub const COMPACT: Self = Self {
        cap_h: 22.0,
        font_size: 11.5,
        cap_gap: 4.0,
        pad_x: 7.0,
        radius: 5,
    };
    pub const STANDARD: Self = Self {
        cap_h: 24.0,
        font_size: 12.0,
        cap_gap: 5.0,
        pad_x: 8.0,
        radius: 5,
    };
    pub const LARGE: Self = Self {
        cap_h: 28.0,
        font_size: 13.5,
        cap_gap: 6.0,
        pad_x: 10.0,
        radius: 6,
    };
}

fn normalize_keycap_token(raw: &str) -> KeycapToken {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "arrow_left" | "left arrow" | "left" | "←" => KeycapToken::ArrowLeft,
        "arrow_right" | "right arrow" | "right" | "→" => KeycapToken::ArrowRight,
        "arrow_up" | "up arrow" | "up" | "↑" => KeycapToken::ArrowUp,
        "arrow_down" | "down arrow" | "down" | "↓" => KeycapToken::ArrowDown,
        "win" | "windows" | "meta" | "super" | "⊞" => KeycapToken::Win,
        "control" => KeycapToken::Text("Ctrl".into()),
        "return" => KeycapToken::Text("Enter".into()),
        "esc" | "escape" => KeycapToken::Text("Esc".into()),
        "page_up" | "page up" => KeycapToken::Text("PgUp".into()),
        "page_down" | "page down" => KeycapToken::Text("PgDn".into()),
        "ctrl" | "alt" | "shift" | "space" | "enter" | "backspace" | "home" | "end" | "insert"
        | "delete" => KeycapToken::Text(crate::winput::hotkey_label(&lower)),
        _ if lower.starts_with("controller_")
            || crate::settings_bridge::parse_hotkey(&lower).is_some()
            || crate::winput::mouse_button_binding(&lower).is_some()
            || (lower.len() == 1 && lower.as_bytes()[0].is_ascii_lowercase())
            || (lower.starts_with('f') && lower.len() <= 3 && lower[1..].parse::<u8>().is_ok()) =>
        {
            KeycapToken::Text(crate::winput::hotkey_label(&lower))
        }
        _ => KeycapToken::Text(trimmed.to_owned()),
    }
}

fn push_chord_tokens(chord: &str, out: &mut Vec<KeycapSegment>) {
    for part in chord.split('+') {
        let p = part.trim();
        if !p.is_empty() {
            out.push(KeycapSegment::Key(normalize_keycap_token(p)));
        }
    }
}

/// Parses a human-readable or canonical shortcut string (e.g. `"Ctrl + Left Arrow"`,
/// `"ctrl+win+space"`, `"Tap Right Ctrl"`, `"Ctrl+1 to Ctrl+5"`, `"Off"`) into
/// individual keycaps and plain-text prefixes.
pub fn parse_shortcut_tokens(raw: &str) -> Vec<KeycapSegment> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.eq_ignore_ascii_case("off") || trimmed.eq_ignore_ascii_case("off (settings)") {
        return vec![KeycapSegment::Prefix(trimmed.to_owned())];
    }
    if trimmed.eq_ignore_ascii_case("xbox / xinput button") {
        return vec![KeycapSegment::Key(KeycapToken::Text(trimmed.to_owned()))];
    }

    let mut out = Vec::new();
    for (g_idx, group) in trimmed.split(" / ").enumerate() {
        if g_idx > 0 {
            out.push(KeycapSegment::Prefix("/".into()));
        }
        let mut rest = group.trim();
        let lower = rest.to_ascii_lowercase();
        if lower.starts_with("double tap ") {
            out.push(KeycapSegment::Prefix("Double tap".into()));
            rest = rest[11..].trim();
        } else if lower.starts_with("tap ") {
            out.push(KeycapSegment::Prefix("Tap".into()));
            rest = rest[4..].trim();
        }

        for (r_idx, part) in rest.split(" to ").enumerate() {
            if r_idx > 0 {
                out.push(KeycapSegment::Prefix("to".into()));
            }
            push_chord_tokens(part, &mut out);
        }
    }
    out
}

fn paint_keycap_token(
    painter: &egui::Painter,
    rect: Rect,
    token: &KeycapToken,
    font: &FontId,
    fg: Color32,
) {
    let c = rect.center();
    match token {
        KeycapToken::ArrowLeft
        | KeycapToken::ArrowRight
        | KeycapToken::ArrowUp
        | KeycapToken::ArrowDown => {
            let dir = match token {
                KeycapToken::ArrowLeft => vec2(-1.0, 0.0),
                KeycapToken::ArrowRight => vec2(1.0, 0.0),
                KeycapToken::ArrowUp => vec2(0.0, -1.0),
                KeycapToken::ArrowDown => vec2(0.0, 1.0),
                _ => Vec2::ZERO,
            };
            let perp = vec2(-dir.y, dir.x);
            let s = (rect.height() * 0.27).clamp(3.8, 6.2);
            let h = (s * 0.62).clamp(2.5, 4.0);
            let st = Stroke::new((rect.height() * 0.068).clamp(1.3, 1.8), fg);
            let tip = c + dir * s;
            painter.line_segment([c - dir * s, tip], st);
            painter.add(Shape::line(
                vec![tip - dir * h + perp * h, tip, tip - dir * h - perp * h],
                st,
            ));
        }
        KeycapToken::Win => {
            let total = (rect.height() * 0.44).clamp(8.4, 12.0);
            let gap = 1.5_f32;
            let cell = ((total - gap) * 0.5).max(3.0);
            let left = c.x - total * 0.5;
            let top = c.y - total * 0.5;
            for row in 0..2 {
                for col in 0..2 {
                    let r = Rect::from_min_size(
                        pos2(left + col as f32 * (cell + gap), top + row as f32 * (cell + gap)),
                        vec2(cell, cell),
                    );
                    painter.rect_filled(r, CornerRadius::same(1), fg);
                }
            }
        }
        KeycapToken::Text(txt) => {
            let max_text_w = (rect.width() - 6.0).max(8.0);
            let gal = layout_clipped_legend(painter, txt, font.clone(), fg, max_text_w);
            painter.galley(
                pos2(c.x - gal.size().x * 0.5, c.y - gal.size().y * 0.5),
                gal,
                fg,
            );
        }
    }
}

enum LaidOutKeySeg {
    Prefix(std::sync::Arc<egui::Galley>),
    Key { token: KeycapToken, w: f32 },
}

struct KeycapLayoutPlan {
    items: Vec<LaidOutKeySeg>,
    ellipsis: Option<std::sync::Arc<egui::Galley>>,
    size: Vec2,
    gap: f32,
    font: FontId,
    clipped: bool,
    has_icon: bool,
}

fn keycap_font(painter: &egui::Painter, size: f32) -> FontId {
    let has_semi = painter
        .ctx()
        .fonts(|f| f.families().contains(&FontFamily::Name("semibold".into())));
    if has_semi {
        FontId::new(size, FontFamily::Name("semibold".into()))
    } else {
        FontId::proportional(size)
    }
}

fn layout_shortcut_keycaps(
    painter: &egui::Painter,
    p: &Palette,
    raw: &str,
    style: KeycapStyle,
    max_w: Option<f32>,
) -> KeycapLayoutPlan {
    let segments = parse_shortcut_tokens(raw);
    let has_icon = segments
        .iter()
        .any(|seg| matches!(seg, KeycapSegment::Key(tok) if tok.is_icon()));
    let font = keycap_font(painter, style.font_size);
    let prefix_font = FontId::proportional((style.font_size - 0.5).max(10.0));
    let min_cap_w = style.cap_h;

    let build_items = |pad_x: f32| -> Vec<(LaidOutKeySeg, f32)> {
        segments
            .iter()
            .map(|seg| match seg {
                KeycapSegment::Prefix(txt) => {
                    let gal = painter.layout_no_wrap(txt.clone(), prefix_font.clone(), p.muted);
                    let w = gal.size().x;
                    (LaidOutKeySeg::Prefix(gal), w)
                }
                KeycapSegment::Key(tok) => {
                    let w = match tok {
                        KeycapToken::Text(txt) => {
                            let tw = painter
                                .layout_no_wrap(txt.clone(), font.clone(), p.fg)
                                .size()
                                .x;
                            (tw + pad_x * 2.0).max(min_cap_w)
                        }
                        _ => min_cap_w,
                    };
                    (
                        LaidOutKeySeg::Key {
                            token: tok.clone(),
                            w,
                        },
                        w,
                    )
                }
            })
            .collect()
    };

    let mut gap = style.cap_gap;
    let mut pairs = build_items(style.pad_x);
    let calc_w = |items: &[(LaidOutKeySeg, f32)], g: f32| -> f32 {
        if items.is_empty() {
            0.0
        } else {
            items.iter().map(|(_, w)| *w).sum::<f32>() + g * items.len().saturating_sub(1) as f32
        }
    };
    let mut total_w = calc_w(&pairs, gap);

    if let Some(limit) = max_w {
        if total_w > limit {
            gap = (style.cap_gap - 1.5).max(2.5);
            pairs = build_items((style.pad_x - 2.0).max(4.0));
            total_w = calc_w(&pairs, gap);
        }
        if total_w > limit {
            let ell = (pairs.len() > 1)
                .then(|| painter.layout_no_wrap("…".into(), prefix_font.clone(), p.muted));
            let ell_w = ell.as_ref().map_or(0.0, |e| e.size().x + gap);
            let first_budget = (limit - ell_w).max(8.0);
            let mut kept = Vec::new();
            let mut acc = 0.0_f32;
            for (seg, w) in pairs {
                if !kept.is_empty() && acc + gap + w + ell_w > limit {
                    break;
                }
                let clamped_w = if kept.is_empty() && w > first_budget {
                    first_budget
                } else {
                    w
                };
                acc += if kept.is_empty() {
                    clamped_w
                } else {
                    gap + clamped_w
                };
                let fixed_seg = match seg {
                    LaidOutKeySeg::Key { token, .. } => LaidOutKeySeg::Key {
                        token,
                        w: clamped_w,
                    },
                    LaidOutKeySeg::Prefix(gal) if gal.size().x > clamped_w => {
                        LaidOutKeySeg::Prefix(layout_clipped_legend(
                            painter,
                            gal.text(),
                            prefix_font.clone(),
                            p.muted,
                            clamped_w,
                        ))
                    }
                    other => other,
                };
                kept.push(fixed_seg);
            }
            let final_w = (acc + ell_w).min(limit);
            return KeycapLayoutPlan {
                items: kept,
                ellipsis: ell,
                size: vec2(final_w, style.cap_h),
                gap,
                font,
                clipped: true,
                has_icon,
            };
        }
    }

    let items = pairs.into_iter().map(|(seg, _)| seg).collect();
    KeycapLayoutPlan {
        items,
        ellipsis: None,
        size: vec2(total_w, style.cap_h),
        gap,
        font,
        clipped: false,
        has_icon,
    }
}

fn paint_keycap_plan(
    painter: &egui::Painter,
    origin_left_center: Pos2,
    p: &Palette,
    style: KeycapStyle,
    plan: KeycapLayoutPlan,
) {
    // Sotto-inspired 3D mechanical keycap: recessed 2px dark skirt + raised face + 1px top sheen.
    let skirt_fill = if p.dark {
        blend(p.bg, Color32::BLACK, 0.45)
    } else {
        blend(p.line, p.muted, 0.32)
    };
    let face_fill = if p.dark {
        blend(p.surface, p.surface2, 0.68)
    } else {
        p.surface
    };
    let cap_stroke = Stroke::new(1.0_f32, p.line);
    let top_sheen = Stroke::new(
        1.0_f32,
        if p.dark {
            p.fg.gamma_multiply(0.20)
        } else {
            Color32::WHITE.gamma_multiply(0.70)
        },
    );
    let text_color = Palette::ensure_text_aa(p.fg, face_fill, p.fg);
    let mut x = origin_left_center.x;
    let cy = origin_left_center.y;

    for (idx, item) in plan.items.into_iter().enumerate() {
        if idx > 0 {
            x += plan.gap;
        }
        match item {
            LaidOutKeySeg::Prefix(gal) => {
                let gw = gal.size().x;
                let gh = gal.size().y;
                painter.galley(pos2(x, cy - gh * 0.5), gal, p.muted);
                x += gw;
            }
            LaidOutKeySeg::Key { token, w } => {
                let cap_rect = Rect::from_min_size(pos2(x, cy - style.cap_h * 0.5), vec2(w, style.cap_h));
                painter.rect_filled(cap_rect, CornerRadius::same(style.radius), skirt_fill);
                painter.rect_stroke(
                    cap_rect,
                    CornerRadius::same(style.radius),
                    cap_stroke,
                    StrokeKind::Inside,
                );
                let face_rect = Rect::from_min_max(
                    pos2(cap_rect.left() + 1.0, cap_rect.top() + 1.0),
                    pos2(
                        (cap_rect.right() - 1.0).max(cap_rect.left() + 2.0),
                        (cap_rect.bottom() - 2.4).max(cap_rect.top() + 4.0),
                    ),
                );
                let face_radius = style.radius.saturating_sub(1);
                painter.rect_filled(face_rect, CornerRadius::same(face_radius), face_fill);
                let inset = (face_radius as f32 * 0.7).max(2.0);
                if face_rect.width() > inset * 2.0 + 2.0 {
                    painter.line_segment(
                        [
                            pos2(face_rect.left() + inset, face_rect.top() + 0.5),
                            pos2(face_rect.right() - inset, face_rect.top() + 0.5),
                        ],
                        top_sheen,
                    );
                }
                paint_keycap_token(painter, face_rect, &token, &plan.font, text_color);
                x += w;
            }
        }
    }
    if let Some(ell) = plan.ellipsis {
        let gh = ell.size().y;
        painter.galley(pos2(x + plan.gap, cy - gh * 0.5), ell, p.muted);
    }
}

/// Paints individual 3D mechanical keycaps left-aligned at `origin_left_center`, returning painted width.
pub fn paint_shortcut_keycaps_left(
    painter: &egui::Painter,
    origin_left_center: Pos2,
    p: &Palette,
    raw: &str,
    style: KeycapStyle,
    max_w: Option<f32>,
) -> f32 {
    let plan = layout_shortcut_keycaps(painter, p, raw, style, max_w);
    let w = plan.size.x;
    paint_keycap_plan(painter, origin_left_center, p, style, plan);
    w
}

/// Paints individual rounded keycaps horizontally and vertically centered at `center`.
pub fn paint_shortcut_keycaps_centered(
    painter: &egui::Painter,
    center: Pos2,
    p: &Palette,
    raw: &str,
    style: KeycapStyle,
    max_w: Option<f32>,
) {
    let plan = layout_shortcut_keycaps(painter, p, raw, style, max_w);
    let origin = pos2(center.x - plan.size.x * 0.5, center.y);
    paint_keycap_plan(painter, origin, p, style, plan);
}

/// Non-interactive individual keycap strip (e.g., shortcut tables and modal live preview).
pub fn shortcut_keycaps(
    ui: &mut Ui,
    p: &Palette,
    raw: &str,
    style: KeycapStyle,
    max_w: Option<f32>,
) -> Response {
    let plan = layout_shortcut_keycaps(ui.painter(), p, raw, style, max_w);
    let show_tip = plan.clipped || plan.has_icon;
    let size = vec2(plan.size.x.max(8.0), plan.size.y);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::hover());
    paint_keycap_plan(ui.painter(), pos2(rect.left(), rect.center().y), p, style, plan);
    if show_tip {
        resp = resp.on_hover_text(raw);
    }
    resp
}

/// Two-column shortcut reference row: left label/help + right-aligned `COMPACT` keycaps
/// (stacking vertically below `360px` so narrow surfaces never crush labels or keycaps).
pub fn shortcut_row(
    ui: &mut Ui,
    p: &Palette,
    key_lbl: &str,
    max_key_ratio: f32,
    add_left: impl FnOnce(&mut Ui),
) {
    let row_w = ui.available_width().max(120.0);
    if row_w < 360.0 {
        ui.vertical(|ui| {
            add_left(ui);
            ui.add_space(4.0);
            shortcut_keycaps(ui, p, key_lbl, KeycapStyle::COMPACT, Some(row_w.max(80.0)));
        });
        return;
    }
    let gap = 10.0_f32;
    let max_key_w = (row_w * max_key_ratio).max(56.0);
    // Wrap right_to_left inside ui.horizontal so egui caps the row height to one line
    // instead of centering vertically across the full remaining scroll viewport.
    ui.horizontal(|ui| {
        ui.set_width(row_w);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            shortcut_keycaps(ui, p, key_lbl, KeycapStyle::COMPACT, Some(max_key_w));
            ui.add_space(gap);
            let left_w = ui.available_width().max(72.0);
            ui.allocate_ui_with_layout(
                vec2(left_w, KeycapStyle::COMPACT.cap_h),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(left_w);
                    ui.set_max_width(left_w);
                    add_left(ui);
                },
            );
        });
    });
}

/// Interactive Wispr Flow-style outer shortcut well containing individual keycaps
/// and a trailing pencil edit icon.
pub fn shortcut_well(
    ui: &mut Ui,
    p: &Palette,
    raw: &str,
    style: KeycapStyle,
    max_w: Option<f32>,
) -> Response {
    let pad_x = 6.0_f32;
    let pad_y = 4.0_f32;
    let edit_gap = 10.0_f32;
    let edit_w = 13.0_f32;
    let inner_max = max_w.map(|w| (w - pad_x * 2.0 - edit_gap - edit_w).max(32.0));
    let plan = layout_shortcut_keycaps(ui.painter(), p, raw, style, inner_max);
    let well_w = (plan.size.x + pad_x * 2.0 + edit_gap + edit_w).max(40.0);
    let well_h = style.cap_h + pad_y * 2.0;

    let (rect, resp) = ui.allocate_exact_size(vec2(well_w, well_h), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, raw));

    let hovered = resp.hovered();
    let fill = if hovered {
        blend(p.bg, p.surface2, 0.45)
    } else {
        p.bg
    };
    let border = if hovered { p.accent } else { p.line_soft() };
    let outer_radius = style.radius.saturating_add(4);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(outer_radius), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(outer_radius),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    paint_keycap_plan(
        painter,
        pos2(rect.left() + pad_x, rect.center().y),
        p,
        style,
        plan,
    );

    let icon_rect = Rect::from_center_size(
        pos2(rect.right() - pad_x - edit_w * 0.5, rect.center().y),
        vec2(edit_w, edit_w),
    );
    draw_icon(
        painter,
        icon_rect,
        Icon::Edit,
        if hovered { p.fg } else { p.muted },
    );

    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(outer_radius.saturating_add(1)),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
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

/// Clean pure-vector theme swatch showing each theme's canvas, surface card, and accent tone.
pub fn paint_shader_jewel(
    painter: &egui::Painter,
    rect: Rect,
    theme: ThemeId,
    active: bool,
    hovered: bool,
    cur: &Palette,
) {
    if !rect.is_positive() || !rect.is_finite() {
        return;
    }
    let tp = theme.palette();
    let radius = if rect.width() >= 42.0 { 9 } else { 7 };
    let cr = CornerRadius::same(radius);
    let clipped = painter.with_clip_rect(rect);
    let s = rect.width().min(rect.height());

    clipped.rect_filled(rect, cr, tp.bg);
    if tp.tactile_3d {
        // Render each Tactile 3D theme's real signature background design inside the swatch well
        let motif_base = tp.grid.map_or(tp.accent, |(b, _, _)| b);
        let m_col = blend(tp.bg, motif_base, 0.44);
        let m_soft = blend(tp.bg, motif_base, 0.28);
        let m_st = Stroke::new(0.95_f32, m_col);
        let m_soft_st = Stroke::new(0.75_f32, m_soft);
        match theme.motif() {
            crate::theme::CanvasMotif::BeaconFresnel => {
                let oc = pos2(rect.right() - 6.0, rect.top() + 6.0);
                for &r in &[10.0_f32, 19.0, 30.0] {
                    clipped.circle_stroke(oc, r, m_st);
                }
                for deg in [125.0_f32, 150.0, 172.0] {
                    let rad = deg.to_radians();
                    clipped.line_segment(
                        [oc, pos2(oc.x + rad.cos() * rect.width(), oc.y + rad.sin() * rect.width())],
                        m_soft_st,
                    );
                }
            }
            crate::theme::CanvasMotif::AcousticSchematic => {
                let mut gx = rect.left() + 6.0;
                while gx < rect.right() - 2.0 {
                    let mut gy = rect.top() + 6.0;
                    while gy < rect.bottom() - 2.0 {
                        clipped.circle_filled(pos2(gx, gy), 0.75, m_col);
                        gy += 8.0;
                    }
                    gx += 8.0;
                }
                clipped.circle_stroke(pos2(rect.right() - 4.0, rect.top() + 8.0), 18.0, m_st);
            }
            crate::theme::CanvasMotif::TopographicContours => {
                for row in 0..4 {
                    let y0 = rect.top() + 8.0 + row as f32 * 11.0;
                    let mut pts = Vec::with_capacity(9);
                    for i in 0..=8 {
                        let t = i as f32 / 8.0;
                        let x = rect.left() + t * rect.width();
                        let dy = (t * std::f32::consts::TAU + row as f32 * 0.9).sin() * 3.2;
                        pts.push(pos2(x, y0 + dy));
                    }
                    clipped.add(Shape::line(pts, m_st));
                }
            }
            crate::theme::CanvasMotif::IsometricDraft => {
                let sp = 11.0_f32;
                let mut gx = rect.left() - rect.height();
                while gx < rect.right() + rect.height() {
                    clipped.line_segment([pos2(gx, rect.top()), pos2(gx + rect.height() * 1.4, rect.bottom())], m_soft_st);
                    clipped.line_segment([pos2(gx, rect.top()), pos2(gx - rect.height() * 1.4, rect.bottom())], m_soft_st);
                    gx += sp;
                }
                clipped.circle_stroke(pos2(rect.right() - 8.0, rect.top() + 8.0), 12.0, m_st);
            }
            crate::theme::CanvasMotif::DraftingGrid => {
                let mut gx = rect.left() + 8.0;
                while gx < rect.right() - 2.0 {
                    clipped.line_segment([pos2(gx, rect.top()), pos2(gx, rect.bottom())], m_soft_st);
                    gx += 10.0;
                }
                let mut gy = rect.top() + 8.0;
                while gy < rect.bottom() - 2.0 {
                    clipped.line_segment([pos2(rect.left(), gy), pos2(rect.right(), gy)], m_soft_st);
                    gy += 10.0;
                }
                clipped.circle_stroke(pos2(rect.right() - 4.0, rect.top() + 4.0), 20.0, m_st);
            }
            crate::theme::CanvasMotif::WoodcutPress => {
                if rect.width() > 8.0 && rect.height() > 8.0 {
                    clipped.rect_stroke(rect.shrink(3.0), CornerRadius::same(5), m_st, StrokeKind::Inside);
                }
                let oc = pos2(rect.right() - 6.0, rect.top() + 6.0);
                for deg in [112.0_f32, 134.0, 156.0, 174.0] {
                    let rad = deg.to_radians();
                    clipped.line_segment(
                        [oc, pos2(oc.x + rad.cos() * rect.width(), oc.y + rad.sin() * rect.width())],
                        m_soft_st,
                    );
                }
            }
            crate::theme::CanvasMotif::GoldenRatioPlate => {
                let rx = rect.left() + 5.5;
                clipped.line_segment([pos2(rx, rect.top()), pos2(rx, rect.bottom())], m_st);
                clipped.line_segment([pos2(rx + 2.5, rect.top()), pos2(rx + 2.5, rect.bottom())], m_soft_st);
                clipped.circle_stroke(pos2(rect.right() - 10.0, rect.top() + 10.0), 14.0, m_st);
            }
            _ => {
                // CymaticIsobars Chladni rosette + waves
                let rc = pos2(rect.right() - 8.0, rect.top() + 10.0);
                let mut petal = Vec::with_capacity(25);
                for i in 0..=24 {
                    let th = (i as f32 / 24.0) * std::f32::consts::TAU;
                    let r = 13.0 * (1.0 + 0.22 * (6.0 * th).cos());
                    petal.push(pos2(rc.x + th.cos() * r, rc.y + th.sin() * r));
                }
                clipped.add(Shape::line(petal, m_st));
            }
        }
        // Subtle top inner recess shadow inside the swatch canvas well
        clipped.line_segment(
            [pos2(rect.left() + 5.0, rect.top() + 1.0), pos2(rect.right() - 5.0, rect.top() + 1.0)],
            Stroke::new(1.0_f32, Color32::from_black_alpha(if tp.dark { 72 } else { 20 })),
        );
    }
    let inset_x = (rect.width() * 0.14).clamp(4.5, 8.5).min(rect.width() * 0.45);
    let inset_y = (rect.height() * 0.15).clamp(4.5, 8.0).min(rect.height() * 0.45);
    let card = Rect::from_min_max(
        pos2(rect.left() + inset_x, rect.top() + inset_y),
        pos2(rect.right() - inset_x, rect.bottom() - inset_y),
    );
    let card_cr = CornerRadius::same(if s >= 42.0 { 6 } else { 4 });
    if tp.tactile_3d {
        // Miniature 3D drop shadow under the elevated studio card
        let mini_sh = egui::epaint::Shadow {
            offset: [0, 2],
            blur: 5,
            spread: 0,
            color: if tp.dark {
                Color32::from_black_alpha(128)
            } else {
                Color32::from_rgba_unmultiplied(tp.fg.r(), tp.fg.g(), tp.fg.b(), 36)
            },
        };
        clipped.add(Shape::from(mini_sh.as_shape(card, card_cr)));
    }
    clipped.rect(
        card,
        card_cr,
        if tp.tactile_3d { tp.card_fill() } else { tp.surface },
        Stroke::new(1.0_f32, tp.line_soft()),
        StrokeKind::Inside,
    );
    if tp.tactile_3d && card.width() >= 18.0 {
        clipped.line_segment(
            [pos2(card.left() + 4.0, card.top() + 1.0), pos2(card.right() - 4.0, card.top() + 1.0)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(if tp.dark { 42 } else { 235 })),
        );
        clipped.line_segment(
            [pos2(card.left() + 4.0, card.bottom() - 1.0), pos2(card.right() - 4.0, card.bottom() - 1.0)],
            Stroke::new(1.0_f32, Color32::from_black_alpha(if tp.dark { 76 } else { 24 })),
        );
    }
    let pad_x = (card.width() * 0.14).clamp(3.5, 6.5);
    let pad_y = (card.height() * 0.18).clamp(4.0, 6.5);
    let pill_h = (card.height() * 0.18).clamp(3.6, 5.5);
    let pill = Rect::from_min_size(
        pos2(card.left() + pad_x, card.top() + pad_y),
        vec2((card.width() - pad_x * 2.0) * 0.56, pill_h),
    );
    if tp.tactile_3d {
        clipped.rect_filled(
            pill.translate(vec2(0.0, 1.0)),
            CornerRadius::same(2),
            Color32::from_black_alpha(if tp.dark { 82 } else { 32 }),
        );
    }
    clipped.rect_filled(pill, CornerRadius::same(2), tp.accent);
    if tp.tactile_3d && pill.width() >= 8.0 {
        clipped.line_segment(
            [pos2(pill.left() + 2.0, pill.top() + 0.8), pos2(pill.right() - 2.0, pill.top() + 0.8)],
            Stroke::new(0.9_f32, Color32::from_white_alpha(86)),
        );
    }
    let line_h = (card.height() * 0.095).clamp(2.0, 2.8);
    let line = Rect::from_min_size(
        pos2(card.left() + pad_x, pill.bottom() + (card.height() * 0.14).clamp(2.5, 4.5)),
        vec2((card.width() - pad_x * 2.0) * 0.82, line_h),
    );
    clipped.rect_filled(line, CornerRadius::same(1), tp.muted.gamma_multiply(0.55));
    if theme.motif() == crate::theme::CanvasMotif::LiquidLightShow {
        // Miniature tilted sticky-note tab + coral mushroom cap dot + golden spiral line for Prism Trip
        let tab = Rect::from_min_size(
            pos2(card.right() - pad_x - 6.0, card.top() + pad_y - 1.0),
            vec2(6.5, 6.0),
        );
        clipped.rect_filled(tab, CornerRadius::same(1), Color32::from_rgb(214, 194, 124));
        let y_mid = card.bottom() - pad_y * 0.85;
        let x0 = card.left() + pad_x;
        let x3 = (card.right() - pad_x - 5.0).max(x0 + 6.0);
        let span = x3 - x0;
        let spiral = vec![
            pos2(x0, y_mid + 0.8),
            pos2(x0 + span * 0.30, y_mid - 1.4),
            pos2(x0 + span * 0.62, y_mid + 1.0),
            pos2(x3, y_mid - 0.8),
        ];
        clipped.add(Shape::line(spiral, Stroke::new(1.3_f32, Color32::from_rgb(91, 217, 164))));
        clipped.circle_filled(
            pos2(card.left() + pad_x + 3.0, y_mid - 2.6),
            2.1,
            Color32::from_rgb(226, 114, 98),
        );
    } else if theme.is_sculpted() {
        let y_mid = card.bottom() - pad_y * 0.9;
        let x0 = card.left() + pad_x;
        let x4 = (card.right() - pad_x - 4.0).max(x0 + 4.0);
        let span = x4 - x0;
        let wave = vec![
            pos2(x0, y_mid + 1.0),
            pos2(x0 + span * 0.25, y_mid - 1.2),
            pos2(x0 + span * 0.50, y_mid + 0.8),
            pos2(x0 + span * 0.75, y_mid - 1.0),
            pos2(x4, y_mid + 0.4),
        ];
        clipped.add(Shape::line(wave, Stroke::new(1.0_f32, tp.accent.gamma_multiply(0.75))));
    }
    if theme.is_textured() {
        clipped.circle_filled(
            pos2(card.right() - pad_x, card.bottom() - pad_y * 0.85),
            1.6,
            tp.accent.gamma_multiply(0.85),
        );
    }

    // Outer border (2px cur.accent active, 1.4px hovered, 1px soft idle)
    let border = if active {
        Stroke::new(2.0_f32, cur.accent)
    } else if hovered {
        Stroke::new(1.4_f32, cur.accent.gamma_multiply(0.75))
    } else {
        Stroke::new(1.0_f32, cur.line_soft())
    };
    painter.rect_stroke(rect, cr, border, StrokeKind::Inside);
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
#[allow(dead_code)]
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
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(4),
            Stroke::new(2.0_f32, p.accent),
            egui::StrokeKind::Inside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Collect the sharpest available base64 PNG icon per lowercased app name, merging
/// deduplicated `app-icons.json` entries with legacy inline `HistoryEntry.app_icon` rows.
pub fn build_app_icon_map<'a>(
    history: &'a [crate::storage::HistoryEntry],
    stored: &'a HashMap<String, String>,
) -> HashMap<String, &'a str> {
    let mut map: HashMap<String, &'a str> = HashMap::new();
    for (k, v) in stored {
        let key = k.trim().to_ascii_lowercase();
        if !key.is_empty() && !v.is_empty() {
            map.insert(key, v.as_str());
        }
    }
    for entry in history {
        let name = entry.app_name.trim();
        let Some(icon) = entry.app_icon.as_deref().filter(|s| !s.is_empty()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let key = name.to_ascii_lowercase();
        let is_sharp = crate::storage::is_sharp_app_icon(icon);
        match map.get(&key) {
            None => {
                map.insert(key, icon);
            }
            Some(prev) => {
                let prev_sharp = crate::storage::is_sharp_app_icon(prev);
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

/// Width-capped dropdown combo box that wraps cleanly inside `horizontal_wrapped`,
/// truncates overflowing labels with an ellipsis, and exposes the full label on hover.
pub fn bounded_combo<R>(
    ui: &mut Ui,
    id: impl Hash,
    selected_text: impl Into<egui::WidgetText>,
    hover_text: Option<&str>,
    width: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let avail_w = if ui.layout().main_wrap() {
        ui.max_rect().width()
    } else {
        ui.available_width()
    };
    let box_w = width.min(avail_w.max(80.0));
    let slot_h = ui.spacing().interact_size.y;
    let allocated = ui.allocate_ui_with_layout(
        vec2(box_w, slot_h),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(box_w);
            let inner = ComboBox::from_id_salt(id)
                .width(box_w)
                .height(260.0)
                .truncate()
                .selected_text(selected_text)
                .show_ui(ui, add_contents);
            let response = if let Some(tip) = hover_text.filter(|t| !t.is_empty()) {
                inner.response.on_hover_text(tip)
            } else {
                inner.response
            };
            egui::InnerResponse::new(inner.inner, response)
        },
    );
    allocated.inner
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
    bounded_combo(ui, id, selected_text, Some(selected_text), width, |ui| {
        for &(val, label) in options {
            if ui.selectable_value(current, val, label).changed() {
                changed = true;
            }
        }
    });
    changed
}

/// Response returned by [`segmented`].
pub struct SegmentedResponse {
    pub clicked: Option<usize>,
    pub hovered: Option<usize>,
    #[cfg(test)]
    pub response: Response,
}

/// Shared GPU-painted segmented control (zero `Frame::default().show`), with automatic
/// compact fallback to a width-capped dropdown (or non-dimmed static pill when disabled).
#[allow(clippy::too_many_arguments)]
pub fn segmented(
    ui: &mut Ui,
    p: &Palette,
    id: impl Hash,
    labels: &[&str],
    tooltips: Option<&[&str]>,
    selected: usize,
    full_width: bool,
    enabled: bool,
) -> SegmentedResponse {
    if labels.is_empty() {
        let (_, rect) = ui.allocate_space(vec2(0.0, 0.0));
        let _response = ui.interact(rect, ui.make_persistent_id(id), Sense::hover());
        return SegmentedResponse {
            clicked: None,
            hovered: None,
            #[cfg(test)]
            response: _response,
        };
    }

    let selected = selected.min(labels.len() - 1);
    let font_id = FontId::proportional(12.5);
    let min_seg_w = labels
        .iter()
        .map(|lbl| {
            ui.fonts(|f| f.layout_no_wrap((*lbl).to_owned(), font_id.clone(), p.fg).size().x)
                + 16.0
        })
        .fold(0.0_f32, f32::max);
    let avail_w = if ui.layout().main_wrap() {
        ui.max_rect().width()
    } else {
        ui.available_width()
    };
    let needed_w = labels.len() as f32 * min_seg_w;
    let height = ui.spacing().interact_size.y.max(28.0);
    let track_stroke = p.segmented_track_stroke();

    if needed_w <= avail_w {
        let bar_w = if full_width { avail_w } else { needed_w };
        let bar_id = ui.make_persistent_id(id);
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let (_, rect) = ui.allocate_space(vec2(bar_w, height));
        let mut resp = ui.interact(rect, bar_id, sense);

        let seg_w = rect.width() / labels.len() as f32;
        let mut clicked = None;
        let mut hovered = None;

        if enabled {
            if resp.hovered() {
                if let Some(pos) = ui.ctx().pointer_hover_pos() {
                    let idx = ((pos.x - rect.left()) / seg_w)
                        .floor()
                        .clamp(0.0, (labels.len() - 1) as f32) as usize;
                    hovered = Some(idx);
                }
            }
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let idx = ((pos.x - rect.left()) / seg_w)
                        .floor()
                        .clamp(0.0, (labels.len() - 1) as f32) as usize;
                    clicked = Some(idx);
                } else {
                    clicked = Some(selected);
                }
            }
            if resp.has_focus() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        resp.id,
                        egui::EventFilter {
                            horizontal_arrows: true,
                            ..Default::default()
                        },
                    );
                });
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
                    clicked = Some(selected.saturating_sub(1));
                } else if ui
                    .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight))
                {
                    clicked = Some((selected + 1).min(labels.len() - 1));
                }
            }
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if let Some(idx) = hovered {
                if let Some(tip) = tooltips
                    .and_then(|t| t.get(idx))
                    .copied()
                    .filter(|s| !s.is_empty())
                {
                    resp = resp.on_hover_text(tip);
                }
            }
        }

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(7),
            p.nav,
            Stroke::new(1.0_f32, track_stroke),
            StrokeKind::Inside,
        );
        if p.tactile_3d && rect.width() >= 20.0 {
            // Sunken 3D milled recess shadow along top inside edge of track
            painter.line_segment(
                [pos2(rect.left() + 6.0, rect.top() + 1.0), pos2(rect.right() - 6.0, rect.top() + 1.0)],
                Stroke::new(1.0_f32, Color32::from_black_alpha(if p.dark { 82 } else { 26 })),
            );
        }

        for (idx, &label) in labels.iter().enumerate() {
            let seg_rect = Rect::from_min_max(
                pos2(rect.left() + idx as f32 * seg_w, rect.top()),
                pos2(rect.left() + (idx + 1) as f32 * seg_w, rect.bottom()),
            );
            let is_selected = idx == selected;
            let is_hovered = enabled && hovered == Some(idx);

            if idx > 0 && idx != selected && idx - 1 != selected {
                let x = seg_rect.left();
                painter.line_segment(
                    [pos2(x, rect.top() + 5.0), pos2(x, rect.bottom() - 5.0)],
                    Stroke::new(1.0_f32, p.line_soft()),
                );
            }

            if is_selected {
                let inner_rect = seg_rect.shrink(2.0);
                let stroke = if enabled {
                    Stroke::new(1.0_f32, p.accent)
                } else {
                    Stroke::new(1.0_f32, track_stroke)
                };
                if p.tactile_3d && enabled {
                    painter.rect_filled(
                        inner_rect.translate(vec2(0.0, 1.0)),
                        CornerRadius::same(5),
                        Color32::from_black_alpha(if p.dark { 88 } else { 28 }),
                    );
                }
                painter.rect(
                    inner_rect,
                    CornerRadius::same(5),
                    p.surface2,
                    stroke,
                    StrokeKind::Inside,
                );
                if p.tactile_3d && enabled && inner_rect.width() >= 14.0 {
                    painter.line_segment(
                        [
                            pos2(inner_rect.left() + 4.0, inner_rect.top() + 1.0),
                            pos2(inner_rect.right() - 4.0, inner_rect.top() + 1.0),
                        ],
                        Stroke::new(1.0_f32, Color32::from_white_alpha(if p.dark { 40 } else { 210 })),
                    );
                }
            } else if is_hovered {
                painter.rect_filled(
                    seg_rect.shrink(2.0),
                    CornerRadius::same(5),
                    blend(p.nav, p.surface2, 0.55),
                );
            }

            let text_color = if is_selected && enabled {
                p.fg
            } else {
                p.muted
            };
            painter.text(
                seg_rect.center(),
                Align2::CENTER_CENTER,
                label,
                font_id.clone(),
                text_color,
            );
        }

        if enabled && resp.has_focus() {
            painter.rect_stroke(
                rect.expand(1.5),
                CornerRadius::same(8),
                Stroke::new(2.0_f32, p.accent),
                StrokeKind::Outside,
            );
        }

        return SegmentedResponse {
            clicked,
            hovered,
            #[cfg(test)]
            response: resp,
        };
    }

    // Compact fallback when equal-width segments exceed available width.
    let selected_label = labels[selected];
    if enabled {
        let selected_tip = tooltips.and_then(|t| t.get(selected)).copied();
        let mut clicked = None;
        let mut hovered = None;
        let combo_w = if full_width {
            avail_w.max(80.0)
        } else {
            avail_w.clamp(80.0, 220.0)
        };
        let _scope_res = ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = ui.spacing().interact_size.y.max(28.0);
            bounded_combo(ui, id, selected_label, selected_tip, combo_w, |ui| {
                for (idx, &lbl) in labels.iter().enumerate() {
                    let mut item_resp =
                        ui.selectable_label(idx == selected, RichText::new(lbl).size(12.5));
                    if let Some(tip) = tooltips
                        .and_then(|t| t.get(idx))
                        .copied()
                        .filter(|s| !s.is_empty())
                    {
                        item_resp = item_resp.on_hover_text(tip);
                    }
                    if item_resp.hovered() {
                        hovered = Some(idx);
                    }
                    if item_resp.clicked() {
                        clicked = Some(idx);
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            })
            .response
        });
        return SegmentedResponse {
            clicked,
            hovered,
            #[cfg(test)]
            response: _scope_res.inner,
        };
    }

    // Disabled compact fallback: static non-dimmed pill (avoids egui's low-contrast alpha dimming).
    let pill_w = if full_width {
        avail_w.max(80.0)
    } else {
        let text_w = ui.fonts(|f| {
            f.layout_no_wrap(selected_label.to_owned(), font_id.clone(), p.muted)
                .size()
                .x
        });
        (text_w + 24.0).min(avail_w.max(80.0))
    };
    let pill_id = ui.make_persistent_id(id);
    let (_, rect) = ui.allocate_space(vec2(pill_w, height));
    let _resp = ui.interact(rect, pill_id, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(7),
        p.nav,
        Stroke::new(1.0_f32, track_stroke),
        StrokeKind::Inside,
    );
    let galley = ui.fonts(|f| {
        let mut job = egui::text::LayoutJob::single_section(
            selected_label.to_owned(),
            egui::TextFormat::simple(font_id.clone(), p.muted),
        );
        job.wrap = egui::text::TextWrapping {
            max_width: (rect.width() - 16.0).max(16.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        f.layout_job(job)
    });
    let text_pos = pos2(
        rect.left() + ((rect.width() - galley.size().x) * 0.5).max(8.0),
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, p.muted);
    SegmentedResponse {
        clicked: None,
        hovered: None,
        #[cfg(test)]
        response: _resp,
    }
}

/// Recessed switch-bar tabs with per-tab vector icons, individual AccessKit selection nodes,
/// hover fill, and Left/Right arrow keyboard navigation.
pub fn icon_tab_switch(
    ui: &mut Ui,
    p: &Palette,
    id: impl Hash,
    items: &[(Icon, &str, &str)],
    selected: usize,
    full_width: bool,
) -> (Option<usize>, Response) {
    let bar_id = ui.make_persistent_id(id);
    if items.is_empty() {
        let (_, rect) = ui.allocate_space(vec2(0.0, 0.0));
        let resp = ui.interact(rect, bar_id, Sense::hover());
        return (None, resp);
    }

    let count = items.len();
    let selected = selected.min(count - 1);
    let active_font = FontId::new(13.0, FontFamily::Name("semibold".into()));
    let idle_font = FontId::proportional(13.0);
    let icon_sz = 14.0_f32;
    let icon_gap = 6.0_f32;
    let max_label_w = items
        .iter()
        .map(|(_, lbl, _)| {
            ui.fonts(|f| {
                f.layout_no_wrap((*lbl).to_owned(), active_font.clone(), p.fg)
                    .size()
                    .x
            })
        })
        .fold(0.0_f32, f32::max);
    let min_seg_w = max_label_w + icon_sz + icon_gap + 24.0;
    let height = ui.spacing().interact_size.y.max(32.0);
    let avail_w = ui.available_width().max(48.0);
    let gap = 2.0_f32;
    let bar_w = if full_width {
        avail_w
    } else {
        (min_seg_w * count as f32 + 4.0 + gap * count.saturating_sub(1) as f32).min(avail_w)
    };

    let (track_rect, track_resp) = ui.allocate_exact_size(vec2(bar_w, height), Sense::hover());
    ui.painter().rect(
        track_rect,
        CornerRadius::same(8),
        p.nav,
        Stroke::new(1.0_f32, p.segmented_track_stroke()),
        StrokeKind::Inside,
    );

    let inner = track_rect.shrink(2.0);
    let total_gaps = gap * count.saturating_sub(1) as f32;
    let seg_w = ((inner.width() - total_gaps) / count as f32).max(0.0);
    let mut clicked = None;

    for (idx, &(icon, label, tip)) in items.iter().enumerate() {
        let x0 = (inner.left() + idx as f32 * (seg_w + gap)).min(inner.right());
        let x1 = if idx + 1 == count {
            inner.right()
        } else {
            (x0 + seg_w).min(inner.right())
        };
        let seg_rect = Rect::from_min_max(pos2(x0, inner.top()), pos2(x1, inner.bottom()));
        let seg_id = bar_id.with(idx);
        let is_selected = idx == selected;

        let mut seg_resp = ui
            .interact(seg_rect, seg_id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if !tip.is_empty() {
            seg_resp = seg_resp.on_hover_text(tip);
        }
        seg_resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, is_selected, label)
        });

        if seg_resp.clicked() {
            clicked = Some(idx);
        }
        if seg_resp.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    seg_id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                );
            });
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
                let next = if idx == 0 { count - 1 } else { idx - 1 };
                clicked = Some(next);
                ui.memory_mut(|m| m.request_focus(bar_id.with(next)));
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) {
                let next = (idx + 1) % count;
                clicked = Some(next);
                ui.memory_mut(|m| m.request_focus(bar_id.with(next)));
            }
        }

        let painter = ui.painter();
        let (icon_col, text_col, font) = if is_selected {
            painter.rect(
                seg_rect,
                CornerRadius::same(6),
                p.surface2,
                Stroke::new(1.0_f32, p.accent),
                StrokeKind::Inside,
            );
            let top_col = Color32::from_white_alpha(if p.dark { 22 } else { 170 });
            painter.line_segment(
                [
                    pos2(seg_rect.left() + 6.0, seg_rect.top() + 0.75),
                    pos2(seg_rect.right() - 6.0, seg_rect.top() + 0.75),
                ],
                Stroke::new(1.0_f32, top_col),
            );
            (p.accent, p.fg, active_font.clone())
        } else {
            if seg_resp.hovered() {
                painter.rect_filled(
                    seg_rect,
                    CornerRadius::same(6),
                    blend(p.nav, p.surface2, 0.55),
                );
            }
            let ic = if seg_resp.hovered() { p.fg } else { p.muted };
            let tc = if seg_resp.hovered() {
                p.fg
            } else {
                blend(p.muted, p.fg, 0.20)
            };
            (ic, tc, idle_font.clone())
        };

        let max_text_w = (seg_rect.width() - icon_sz - icon_gap - 12.0).max(0.0);
        let galley = layout_clipped_legend(painter, label, font, text_col, max_text_w);
        let content_w = icon_sz + icon_gap + galley.size().x;
        let start_x = (seg_rect.center().x - content_w * 0.5).max(seg_rect.left() + 4.0);
        let icon_rect = Rect::from_center_size(
            pos2(start_x + icon_sz * 0.5, seg_rect.center().y),
            vec2(icon_sz, icon_sz),
        );
        draw_icon(painter, icon_rect, icon, icon_col);
        let text_clip = Rect::from_min_max(
            pos2(start_x + icon_sz + icon_gap, seg_rect.top()),
            pos2((seg_rect.right() - 4.0).max(start_x + icon_sz + icon_gap), seg_rect.bottom()),
        );
        painter.with_clip_rect(text_clip).galley(
            pos2(
                text_clip.left(),
                seg_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            text_col,
        );

        if seg_resp.has_focus() {
            painter.rect_stroke(
                seg_rect,
                CornerRadius::same(6),
                Stroke::new(2.0_f32, p.accent),
                StrokeKind::Inside,
            );
        }
    }

    (clicked, track_resp)
}

/// Shared two-column preference row (stacks cleanly below 540 px) promoted verbatim from Settings.
pub fn grouped_pref_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: Option<&str>,
    help: Option<&str>,
    subtitle_color: Color32,
    right: impl FnOnce(&mut Ui),
) {
    ui.add_space(8.0);
    let sub = subtitle.map(str::trim).filter(|s| !s.is_empty());
    let narrow = ui.available_width() < 540.0;
    if narrow {
        ui.vertical(|ui| {
            label_with_help(ui, p, title, 13.5, true, help);
            if let Some(sub) = sub {
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(sub).size(12.0).color(subtitle_color)).wrap());
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                right(ui);
            });
        });
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 6.0);
            let left_w = (ui.available_width() - 270.0).max(220.0);
            let min_h = 28.0_f32;
            let layout = if sub.is_some() {
                egui::Layout::top_down(egui::Align::Min)
            } else {
                egui::Layout::left_to_right(egui::Align::Center)
            };
            ui.allocate_ui_with_layout(vec2(left_w, if sub.is_some() { 0.0 } else { min_h }), layout, |ui| {
                ui.set_width(left_w);
                ui.set_max_width(left_w);
                label_with_help(ui, p, title, 13.5, true, help);
                if let Some(sub) = sub {
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(RichText::new(sub).size(12.0).color(subtitle_color))
                            .wrap(),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
        });
    }
    ui.add_space(8.0);
}

pub struct VoicePickerItem<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub subtitle: Option<&'a str>,
    pub preview_key: String,
    pub preview_enabled: bool,
    pub preview_disabled_reason: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoicePickerEvent {
    Selected(usize),
    Preview(usize),
    StopPreview,
}

/// Width-clamped voice dropdown with inline per-voice Play/Stop preview buttons (which keep the
/// popup open for rapid comparison) plus an adjacent Preview/Stop button for the selected voice.
#[allow(clippy::too_many_arguments)]
pub fn voice_picker_combo(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    selected_idx: usize,
    selected_text: &str,
    max_combo_w: f32,
    items: &[VoicePickerItem<'_>],
    active_preview_key: Option<&str>,
    preview_loading: bool,
    mut filter: Option<&mut String>,
) -> Option<VoicePickerEvent> {
    let avail_w = if ui.layout().main_wrap() {
        ui.max_rect().width()
    } else {
        ui.available_width()
    };
    let btn_w = 82.0_f32;
    let gap = 6.0_f32;
    let combo_w = (avail_w - btn_w - gap).clamp(80.0, max_combo_w);
    let total_w = (combo_w + gap + btn_w).min(avail_w.max(80.0 + gap + btn_w));
    let slot_h = ui.spacing().interact_size.y.max(30.0);
    let mut event: Option<VoicePickerEvent> = None;

    ui.allocate_ui_with_layout(
        vec2(total_w, slot_h),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
        ui.set_width(total_w);
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            vec2(combo_w, slot_h),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(combo_w);
                let inner = ComboBox::from_id_salt(id)
                    .width(combo_w)
                    .height(260.0)
                    .truncate()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        let popup_w = 270.0_f32.max(combo_w).min(340.0);
                        ui.set_min_width(popup_w);
                        ui.set_max_width(popup_w);
                        let show_filter = filter.is_some() && items.len() > 8;
                        if show_filter {
                            if let Some(q) = filter.as_deref_mut() {
                                ui.add(
                                    egui::TextEdit::singleline(q)
                                        .id(Id::new((id, "filter")))
                                        .hint_text("Filter voices…")
                                        .desired_width(popup_w - 8.0),
                                );
                                ui.add_space(4.0);
                            }
                        }
                        let needle = if show_filter {
                            filter
                                .as_deref()
                                .map(|s| s.trim().to_ascii_lowercase())
                                .unwrap_or_default()
                        } else {
                            String::new()
                        };
                        let mut any_shown = false;
                        for (idx, item) in items.iter().enumerate() {
                            if !needle.is_empty() {
                                let matches_label =
                                    item.label.to_ascii_lowercase().contains(&needle);
                                let matches_sub = item
                                    .subtitle
                                    .is_some_and(|s| s.to_ascii_lowercase().contains(&needle));
                                let matches_id = item.id.to_ascii_lowercase().contains(&needle);
                                if !matches_label && !matches_sub && !matches_id {
                                    continue;
                                }
                            }
                            any_shown = true;
                            let is_selected = idx == selected_idx;
                            let is_active = active_preview_key
                                .is_some_and(|k| k == item.preview_key.as_str());
                            ui.horizontal(|ui| {
                                ui.set_max_width(popup_w);
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                let can_preview_row = is_active || item.preview_enabled;
                                let (icon_rect, icon_resp) = ui.allocate_exact_size(
                                    vec2(24.0, 22.0),
                                    if can_preview_row {
                                        Sense::click()
                                    } else {
                                        Sense::hover()
                                    },
                                );
                                let bg = if is_active {
                                    blend(p.surface2, p.accent, 0.22)
                                } else if can_preview_row && icon_resp.hovered() {
                                    p.surface2
                                } else {
                                    Color32::TRANSPARENT
                                };
                                let border = if is_active {
                                    Stroke::new(1.0_f32, p.accent)
                                } else if can_preview_row && icon_resp.hovered() {
                                    Stroke::new(1.0_f32, p.line)
                                } else {
                                    Stroke::NONE
                                };
                                ui.painter().rect(
                                    icon_rect,
                                    CornerRadius::same(6),
                                    bg,
                                    border,
                                    StrokeKind::Inside,
                                );
                                let fg = if is_active {
                                    p.accent
                                } else if !can_preview_row {
                                    p.disabled_btn_fg()
                                } else if icon_resp.hovered() {
                                    p.fg
                                } else {
                                    p.muted
                                };
                                draw_icon(
                                    ui.painter(),
                                    icon_rect.shrink(5.0),
                                    if is_active { Icon::Stop } else { Icon::Play },
                                    fg,
                                );
                                let row_tip = if is_active {
                                    if preview_loading {
                                        "Loading preview… click to stop"
                                    } else {
                                        "Stop voice preview"
                                    }
                                } else if can_preview_row {
                                    "Preview this voice"
                                } else {
                                    item.preview_disabled_reason
                                        .unwrap_or("Voice preview is currently unavailable.")
                                };
                                let icon_resp = icon_resp.on_hover_text(row_tip);
                                if can_preview_row
                                    && icon_resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                {
                                    event = Some(if is_active {
                                        VoicePickerEvent::StopPreview
                                    } else {
                                        VoicePickerEvent::Preview(idx)
                                    });
                                }

                                let row_text = if let Some(sub) = item.subtitle.filter(|s| !s.is_empty()) {
                                    format!("{} ({sub})", item.label)
                                } else {
                                    item.label.to_owned()
                                };
                                let sel_w = ui.available_width().max(80.0);
                                let mut sel_resp = ui.add_sized(
                                    vec2(sel_w, 22.0),
                                    egui::SelectableLabel::new(
                                        is_selected,
                                        RichText::new(&row_text).size(12.5),
                                    ),
                                );
                                let full_tip = if let Some(sub) = item.subtitle.filter(|s| !s.is_empty()) {
                                    format!("{} — {sub}", item.label)
                                } else {
                                    item.label.to_owned()
                                };
                                sel_resp = sel_resp.on_hover_text(full_tip);
                                if sel_resp.clicked() {
                                    event = Some(VoicePickerEvent::Selected(idx));
                                    ui.memory_mut(|m| m.close_popup());
                                }
                            });
                        }
                        if !any_shown {
                            ui.label(RichText::new("No matching voices").size(12.0).color(p.muted));
                        }
                    });
                inner.response.on_hover_text(selected_text);
            },
        );

        let selected_item = items.get(selected_idx);
        let selected_active = selected_item.is_some_and(|it| {
            active_preview_key.is_some_and(|k| k == it.preview_key.as_str())
        });
        let can_click_btn = selected_active || selected_item.is_some_and(|it| it.preview_enabled);
        let (btn_rect, btn_resp) = ui.allocate_exact_size(
            vec2(btn_w, slot_h),
            if can_click_btn {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let (fg, fill, stroke) = if selected_active {
            (
                p.accent,
                blend(p.surface, p.accent, if p.dark { 0.18 } else { 0.10 }),
                Stroke::new(1.0_f32, p.accent),
            )
        } else if !can_click_btn {
            (
                p.disabled_btn_fg(),
                p.disabled_btn_fill(),
                Stroke::new(1.0_f32, p.line_soft()),
            )
        } else if btn_resp.hovered() {
            (p.fg, p.surface2, Stroke::new(1.0_f32, p.accent))
        } else {
            (p.fg, p.surface, Stroke::new(1.0_f32, p.line))
        };
        ui.painter().rect(
            btn_rect,
            CornerRadius::same(8),
            fill,
            stroke,
            StrokeKind::Inside,
        );
        let icon = if selected_active { Icon::Stop } else { Icon::Play };
        let icon_rect = Rect::from_center_size(
            pos2(btn_rect.left() + 15.0, btn_rect.center().y),
            vec2(11.0, 11.0),
        );
        draw_icon(ui.painter(), icon_rect, icon, fg);
        let btn_lbl = if selected_active {
            if preview_loading { "…" } else { "Stop" }
        } else {
            "Preview"
        };
        ui.painter().text(
            pos2(btn_rect.left() + 25.0, btn_rect.center().y),
            Align2::LEFT_CENTER,
            btn_lbl,
            FontId::new(12.5, FontFamily::Name("semibold".into())),
            fg,
        );
        let btn_tip = if selected_active {
            "Stop voice preview"
        } else if can_click_btn {
            "Preview selected voice"
        } else {
            selected_item
                .and_then(|it| it.preview_disabled_reason)
                .unwrap_or("Voice preview is currently unavailable.")
        };
        let btn_resp = btn_resp.on_hover_text(btn_tip);
        if can_click_btn
            && btn_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            if selected_active {
                event = Some(VoicePickerEvent::StopPreview);
            } else if selected_item.is_some() {
                event = Some(VoicePickerEvent::Preview(selected_idx));
            }
        }
        },
    );

    event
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
            Icon::Paste,
            Icon::Cut,
            Icon::Plug,
            Icon::Edit,
            Icon::Refresh,
            Icon::Moon,
            Icon::Wave,
            Icon::Screen,
            Icon::AudioFile,
            Icon::ChevronUp,
            Icon::Menu,
            Icon::ChevronLeft,
            Icon::ChevronRight,
            Icon::ArrowLeft,
            Icon::Sun,
            Icon::HalfCircle,
            Icon::Shuffle,
            Icon::Grid,
            Icon::ReportIssue,
            Icon::Close,
            Icon::Sound,
            Icon::SoundOff,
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

    #[test]
    fn bounded_combo_wraps_cleanly_in_horizontal_wrapped_and_never_overflows() {
        let ctx = egui::Context::default();
        let long_label = "Very Long Microphone Or Model Name That Exceeds A 168px Combo Box Budget By Far";
        let mut combo_rect = Rect::NOTHING;
        let mut prefix_rect = Rect::NOTHING;
        let mut max_right = 0.0_f32;
        let row_w = 240.0_f32;

        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 220.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.allocate_ui_with_layout(
                        vec2(row_w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(row_w);
                            max_right = ui.max_rect().right();
                            ui.horizontal_wrapped(|ui| {
                                prefix_rect = ui.label("Leading status text taking space:").rect;
                                combo_rect = bounded_combo(
                                    ui,
                                    "test_wrapped_combo",
                                    long_label,
                                    Some(long_label),
                                    168.0,
                                    |ui| {
                                        let _ = ui.selectable_label(true, long_label);
                                    },
                                )
                                .response
                                .rect;
                            });
                        },
                    );
                });
            },
        );

        assert!(
            combo_rect.top() >= prefix_rect.bottom() - 1.0,
            "bounded_combo ({combo_rect:?}) should wrap below prefix ({prefix_rect:?}) when < 168px remains"
        );
        assert!(
            combo_rect.right() <= max_right + 1.0,
            "bounded_combo right {:.1} exceeded row max_right {:.1}",
            combo_rect.right(),
            max_right
        );
        assert!(
            combo_rect.width() <= 169.0 && combo_rect.width() >= 160.0,
            "bounded_combo should keep ~168px width on wrapped line, got {:.1}",
            combo_rect.width()
        );
        let mut text_right = 0.0_f32;
        for clipped in &out.shapes {
            if let Shape::Text(t) = &clipped.shape {
                text_right = text_right.max(t.pos.x + t.galley.size().x);
            }
        }
        assert!(
            text_right <= max_right + 1.0,
            "truncated galley text right {text_right:.1} overflowed {max_right:.1}"
        );
    }

    #[test]
    fn voice_picker_combo_inline_preview_keeps_popup_open_and_selection_closes_it() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .insert(egui::FontFamily::Name("semibold".into()), prop);
        ctx.set_fonts(fonts);
        let p = ThemeId::ClassicBlueprint.palette();
        let items = [
            VoicePickerItem {
                id: "v0",
                label: "Alpha",
                subtitle: Some("Warm"),
                preview_key: "test:v0".into(),
                preview_enabled: true,
                preview_disabled_reason: None,
            },
            VoicePickerItem {
                id: "v1",
                label: "Beta",
                subtitle: Some("Crisp"),
                preview_key: "test:v1".into(),
                preview_enabled: true,
                preview_disabled_reason: None,
            },
        ];

        let run_step = |selected: usize,
                        active: Option<&str>,
                        events: Vec<egui::Event>,
                        t: f64|
         -> (Option<VoicePickerEvent>, egui::FullOutput, Vec<(String, Rect)>, Vec<Rect>) {
            let mut ev = None;
            let mut text_rects = Vec::new();
            let mut icon_rects = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 400.0))),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ev = voice_picker_combo(
                            ui,
                            &p,
                            "test_voice_picker",
                            selected,
                            items[selected].label,
                            195.0,
                            &items,
                            active,
                            false,
                            None,
                        );
                    });
                },
            );
            fn walk_texts(shape: &Shape, out: &mut Vec<(String, Rect)>) {
                match shape {
                    Shape::Text(t) => {
                        out.push((
                            t.galley.text().to_owned(),
                            Rect::from_min_size(t.pos, t.galley.size()),
                        ));
                    }
                    Shape::Vec(v) => v.iter().for_each(|s| walk_texts(s, out)),
                    _ => {}
                }
            }
            for c in &out.shapes {
                walk_texts(&c.shape, &mut text_rects);
                find_rects_of_size(&c.shape, 24.0, 22.0, &mut icon_rects);
            }
            icon_rects.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
            (ev, out, text_rects, icon_rects)
        };

        let mut time_cursor = 0.0_f64;
        let click_at = |selected: usize,
                        active: Option<&str>,
                        pos: Pos2,
                        tc: &mut f64|
         -> (Option<VoicePickerEvent>, Vec<(String, Rect)>, Vec<Rect>) {
            for evs in [
                vec![egui::Event::PointerMoved(pos)],
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ] {
                *tc += 0.05;
                let _ = run_step(selected, active, evs, *tc);
            }
            *tc += 0.05;
            let (ev, _, texts, icons) = run_step(
                selected,
                active,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                *tc,
            );
            (ev, texts, icons)
        };

        // Frame 1: find the Preview button and ComboBox button.
        let (ev1, _, texts1, _) = run_step(0, None, Vec::new(), time_cursor);
        assert!(ev1.is_none());
        let preview_pos = texts1
            .iter()
            .find(|(t, _)| t == "Preview")
            .expect("Preview button")
            .1
            .center();
        let combo_pos = texts1
            .iter()
            .find(|(t, _)| t == "Alpha")
            .expect("ComboBox label")
            .1
            .center();

        // Clicking Preview when idle emits Preview(0).
        let (ev_btn, _, _) = click_at(0, None, preview_pos, &mut time_cursor);
        assert_eq!(ev_btn, Some(VoicePickerEvent::Preview(0)));

        // Clicking Stop when active emits StopPreview.
        time_cursor += 0.05;
        let (ev_stop, _, texts_active, _) = run_step(0, Some("test:v0"), Vec::new(), time_cursor);
        assert!(ev_stop.is_none());
        let stop_pos = texts_active
            .iter()
            .find(|(t, _)| t == "Stop")
            .expect("Stop button")
            .1
            .center();
        let (ev_stop_click, _, _) = click_at(0, Some("test:v0"), stop_pos, &mut time_cursor);
        assert_eq!(ev_stop_click, Some(VoicePickerEvent::StopPreview));

        // Open the dropdown popup by clicking the ComboBox.
        let (_, mut texts_open, mut icons_open) = click_at(0, None, combo_pos, &mut time_cursor);
        if !texts_open.iter().any(|(t, _)| t.contains("Beta")) {
            time_cursor += 0.05;
            let step = run_step(0, None, Vec::new(), time_cursor);
            texts_open = step.2;
            icons_open = step.3;
        }
        assert_eq!(icons_open.len(), 2, "expected 2 inline preview buttons in open popup");
        let beta_row = texts_open
            .iter()
            .find(|(t, _)| t.contains("Beta"))
            .expect("Beta item in open popup")
            .1;
        let inline_play_pos = icons_open[1].center();
        let (ev_inline, _, _) = click_at(0, None, inline_play_pos, &mut time_cursor);
        assert_eq!(ev_inline, Some(VoicePickerEvent::Preview(1)));
        time_cursor += 0.05;
        let (_, _, texts_after_inline, _) = run_step(0, Some("test:v1"), Vec::new(), time_cursor);
        assert!(
            texts_after_inline.iter().any(|(t, _)| t.contains("Beta")),
            "inline preview click must keep the voice dropdown open"
        );

        // Clicking the Beta label selects index 1 and closes the popup on the next frame.
        let (ev_sel, _, _) = click_at(0, Some("test:v1"), beta_row.center(), &mut time_cursor);
        assert_eq!(ev_sel, Some(VoicePickerEvent::Selected(1)));
        time_cursor += 0.05;
        let (_, _, texts_closed, _) = run_step(1, Some("test:v1"), Vec::new(), time_cursor);
        assert!(
            !texts_closed.iter().any(|(t, _)| t.contains("Alpha (Warm)")),
            "selecting a voice must close the popup"
        );
    }

    #[test]
    fn parse_shortcut_tokens_handles_arrows_win_prefixes_ranges_and_off() {
        assert_eq!(
            parse_shortcut_tokens("Ctrl + Left Arrow"),
            vec![
                KeycapSegment::Key(KeycapToken::Text("Ctrl".into())),
                KeycapSegment::Key(KeycapToken::ArrowLeft),
            ]
        );
        assert_eq!(
            parse_shortcut_tokens("ctrl+arrow_left"),
            vec![
                KeycapSegment::Key(KeycapToken::Text("Ctrl".into())),
                KeycapSegment::Key(KeycapToken::ArrowLeft),
            ]
        );
        assert_eq!(
            parse_shortcut_tokens("Ctrl + Win + Space"),
            vec![
                KeycapSegment::Key(KeycapToken::Text("Ctrl".into())),
                KeycapSegment::Key(KeycapToken::Win),
                KeycapSegment::Key(KeycapToken::Text("Space".into())),
            ]
        );
        assert_eq!(
            parse_shortcut_tokens("Tap Ctrl + Left Arrow"),
            vec![
                KeycapSegment::Prefix("Tap".into()),
                KeycapSegment::Key(KeycapToken::Text("Ctrl".into())),
                KeycapSegment::Key(KeycapToken::ArrowLeft),
            ]
        );
        assert_eq!(
            parse_shortcut_tokens("Ctrl+1 to Ctrl+5"),
            vec![
                KeycapSegment::Key(KeycapToken::Text("Ctrl".into())),
                KeycapSegment::Key(KeycapToken::Text("1".into())),
                KeycapSegment::Prefix("to".into()),
                KeycapSegment::Key(KeycapToken::Text("Ctrl".into())),
                KeycapSegment::Key(KeycapToken::Text("5".into())),
            ]
        );
        assert_eq!(
            parse_shortcut_tokens("Ctrl+Enter / Ctrl+Shift+Enter"),
            vec![
                KeycapSegment::Key(KeycapToken::Text("Ctrl".into())),
                KeycapSegment::Key(KeycapToken::Text("Enter".into())),
                KeycapSegment::Prefix("/".into()),
                KeycapSegment::Key(KeycapToken::Text("Ctrl".into())),
                KeycapSegment::Key(KeycapToken::Text("Shift".into())),
                KeycapSegment::Key(KeycapToken::Text("Enter".into())),
            ]
        );
        assert_eq!(
            parse_shortcut_tokens("Right Ctrl"),
            vec![KeycapSegment::Key(KeycapToken::Text("Right Ctrl".into()))]
        );
        assert_eq!(
            parse_shortcut_tokens("Mouse Back"),
            vec![KeycapSegment::Key(KeycapToken::Text("Mouse Back".into()))]
        );
        assert_eq!(
            parse_shortcut_tokens("ctrl_r"),
            vec![KeycapSegment::Key(KeycapToken::Text("Right Ctrl".into()))]
        );
        assert_eq!(
            parse_shortcut_tokens("mouse_back"),
            vec![KeycapSegment::Key(KeycapToken::Text("Mouse Back".into()))]
        );
        assert_eq!(
            parse_shortcut_tokens("scroll_lock"),
            vec![KeycapSegment::Key(KeycapToken::Text("Scroll Lock".into()))]
        );
        assert_eq!(
            parse_shortcut_tokens("f5"),
            vec![KeycapSegment::Key(KeycapToken::Text("F5".into()))]
        );
        assert_eq!(
            parse_shortcut_tokens("k"),
            vec![KeycapSegment::Key(KeycapToken::Text("K".into()))]
        );
        assert_eq!(
            parse_shortcut_tokens("custom_key"),
            vec![KeycapSegment::Key(KeycapToken::Text("custom_key".into()))]
        );
        assert_eq!(
            parse_shortcut_tokens("CONTROLLER_A"),
            vec![KeycapSegment::Key(KeycapToken::Text("Controller A".into()))]
        );
        assert_eq!(
            parse_shortcut_tokens("controller_left_bumper"),
            vec![KeycapSegment::Key(KeycapToken::Text(
                "Controller Left Bumper".into()
            ))]
        );
        assert_eq!(
            parse_shortcut_tokens("Off"),
            vec![KeycapSegment::Prefix("Off".into())]
        );
        assert_eq!(
            parse_shortcut_tokens("Off (Settings)"),
            vec![KeycapSegment::Prefix("Off (Settings)".into())]
        );
    }

    #[test]
    fn shortcut_well_and_keycaps_render_individual_outlines_and_vector_icons() {
        let ctx = egui::Context::default();
        let p = ThemeId::ClassicBlueprint.palette();
        let mut well_rect = Rect::NOTHING;
        let mut constrained_rect = Rect::NOTHING;
        let mut single_tight_rect = Rect::NOTHING;
        let mut tight_well_rect = Rect::NOTHING;
        let mut win_rect = Rect::NOTHING;

        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 280.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    well_rect = shortcut_well(
                        ui,
                        &p,
                        "Ctrl + Left Arrow",
                        KeycapStyle::STANDARD,
                        Some(240.0),
                    )
                    .rect;
                    ui.add_space(8.0);
                    win_rect = shortcut_keycaps(
                        ui,
                        &p,
                        "Ctrl + Win + Space",
                        KeycapStyle::COMPACT,
                        Some(240.0),
                    )
                    .rect;
                    ui.add_space(8.0);
                    constrained_rect = shortcut_keycaps(
                        ui,
                        &p,
                        "Ctrl+Enter / Ctrl+Shift+Enter",
                        KeycapStyle::COMPACT,
                        Some(95.0),
                    )
                    .rect;
                    ui.add_space(8.0);
                    single_tight_rect = shortcut_keycaps(
                        ui,
                        &p,
                        "Xbox / XInput Button",
                        KeycapStyle::COMPACT,
                        Some(72.0),
                    )
                    .rect;
                    ui.add_space(8.0);
                    tight_well_rect = shortcut_well(
                        ui,
                        &p,
                        "Ctrl + Left Arrow",
                        KeycapStyle::STANDARD,
                        Some(78.0),
                    )
                    .rect;
                });
            },
        );

        let mut texts = Vec::new();
        let mut text_bounds = Vec::new();
        let mut rects = Vec::new();
        fn walk_shapes(
            s: &Shape,
            texts: &mut Vec<String>,
            text_bounds: &mut Vec<(String, Rect)>,
            rects: &mut Vec<Rect>,
        ) {
            match s {
                Shape::Text(t) => {
                    let b = Rect::from_min_size(t.pos, t.galley.size());
                    texts.push(t.galley.text().to_owned());
                    text_bounds.push((t.galley.text().to_owned(), b));
                }
                Shape::Rect(r) => rects.push(r.rect),
                Shape::Vec(v) => v.iter().for_each(|x| walk_shapes(x, texts, text_bounds, rects)),
                _ => {}
            }
        }
        out.shapes
            .iter()
            .for_each(|c| walk_shapes(&c.shape, &mut texts, &mut text_bounds, &mut rects));

        assert!(texts.iter().any(|t| t == "Ctrl"), "expected Ctrl keycap label, got {texts:?}");
        assert!(texts.iter().any(|t| t == "Space"), "expected Space keycap label, got {texts:?}");
        for t in &texts {
            assert!(!t.contains("Left Arrow"), "must render vector arrow instead of text, got {t:?}");
            assert!(!t.contains('+'), "must not render '+' between keycaps, got {t:?}");
            for ch in ['✓', '▾', '←', '→', '↑', '↓', '⊞'] {
                assert!(!t.contains(ch), "must never emit Unicode symbol {ch:?} in {t:?}");
            }
        }

        // Standard keycaps in shortcut_well have height 24.0; expect >= 2 inner keycap rects.
        let standard_caps: Vec<Rect> = rects
            .iter()
            .copied()
            .filter(|r| (r.height() - KeycapStyle::STANDARD.cap_h).abs() < 0.5 && well_rect.contains(r.center()))
            .collect();
        assert!(
            standard_caps.len() >= 2,
            "expected >= 2 keycap rect paints inside shortcut_well, got {standard_caps:?}"
        );

        // Win key renders 4 small square pane rects inside win_rect.
        let win_panes: Vec<Rect> = rects
            .iter()
            .copied()
            .filter(|r| win_rect.contains(r.center()) && (r.width() - r.height()).abs() < 0.2 && r.width() < 7.0)
            .collect();
        assert_eq!(win_panes.len(), 4, "Win key must paint 4 filled pane rects, got {win_panes:?}");

        assert!(
            constrained_rect.width() <= 95.5,
            "constrained shortcut_keycaps width {:.1} exceeded 95.0",
            constrained_rect.width()
        );
        assert!(
            single_tight_rect.width() <= 72.5,
            "single tight shortcut_keycaps width {:.1} exceeded 72.0",
            single_tight_rect.width()
        );
        for (txt, b) in &text_bounds {
            if single_tight_rect.intersects(*b) {
                assert!(
                    b.right() <= single_tight_rect.right() + 0.5,
                    "single tight token {txt:?} overflowed right bound {:.1} > {:.1}",
                    b.right(),
                    single_tight_rect.right()
                );
            }
            if tight_well_rect.intersects(*b) {
                assert!(
                    b.right() <= tight_well_rect.right() - 18.0,
                    "tight shortcut_well text {txt:?} overlapped trailing edit icon ({:.1} > {:.1})",
                    b.right(),
                    tight_well_rect.right() - 18.0
                );
            }
        }
        assert!(
            tight_well_rect.width() <= 78.5,
            "tight shortcut_well width {:.1} exceeded 78.0",
            tight_well_rect.width()
        );
    }

    #[test]
    fn shortcut_row_aligns_wide_side_by_side_and_stacks_narrow() {
        let p = ThemeId::ClassicBlueprint.palette();
        let label_text = "Command Mode to rewrite or edit highlighted text";

        let collect = |panel_w: f32| -> (Rect, Option<Rect>, Option<f32>, Option<f32>, Option<f32>) {
            let ctx = egui::Context::default();
            let mut row_rect = Rect::NOTHING;
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(panel_w, 260.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        row_rect = ui
                            .vertical(|ui| {
                                shortcut_row(ui, &p, "Ctrl + Left Arrow", 0.50, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(label_text).size(13.0).color(p.muted),
                                        )
                                        .wrap(),
                                    );
                                });
                            })
                            .response
                            .rect;
                    });
                },
            );

            let mut left_rect: Option<Rect> = None;
            let mut keycap_min_x: Option<f32> = None;
            let mut keycap_max_x: Option<f32> = None;
            let mut keycap_min_y: Option<f32> = None;
            fn walk(
                s: &Shape,
                left_rect: &mut Option<Rect>,
                kmin_x: &mut Option<f32>,
                kmax_x: &mut Option<f32>,
                kmin_y: &mut Option<f32>,
            ) {
                match s {
                    Shape::Text(t) => {
                        let b = Rect::from_min_size(t.pos, t.galley.size());
                        if t.galley.text().contains("Command Mode") {
                            *left_rect = Some(left_rect.map_or(b, |prev| prev.union(b)));
                        }
                    }
                    Shape::Rect(r)
                        if (r.rect.height() - KeycapStyle::COMPACT.cap_h).abs() < 0.5 =>
                    {
                        *kmin_x = Some(kmin_x.map_or(r.rect.left(), |m| m.min(r.rect.left())));
                        *kmax_x = Some(kmax_x.map_or(r.rect.right(), |m| m.max(r.rect.right())));
                        *kmin_y = Some(kmin_y.map_or(r.rect.top(), |m| m.min(r.rect.top())));
                    }
                    Shape::Vec(v) => v
                        .iter()
                        .for_each(|x| walk(x, left_rect, kmin_x, kmax_x, kmin_y)),
                    _ => {}
                }
            }
            out.shapes.iter().for_each(|c| {
                walk(
                    &c.shape,
                    &mut left_rect,
                    &mut keycap_min_x,
                    &mut keycap_max_x,
                    &mut keycap_min_y,
                )
            });
            (row_rect, left_rect, keycap_min_x, keycap_max_x, keycap_min_y)
        };

        let (wide_row, wide_left, wide_kmin_x, wide_kmax_x, _) = collect(420.0);
        let wide_left = wide_left.expect("wide shortcut_row must render left label");
        let wide_kmin_x = wide_kmin_x.expect("wide shortcut_row must render COMPACT keycaps");
        let wide_kmax_x = wide_kmax_x.unwrap();
        assert!(
            wide_left.right() <= wide_kmin_x + 0.5,
            "wide left label ({:.1}) overlapped keycaps ({:.1})",
            wide_left.right(),
            wide_kmin_x
        );
        assert!(
            wide_kmax_x <= wide_row.right() + 0.5,
            "wide keycaps overflowed row right ({:.1} > {:.1})",
            wide_kmax_x,
            wide_row.right()
        );
        assert!(
            wide_row.height() < 80.0,
            "wide shortcut_row height {:.1} bloated across viewport",
            wide_row.height()
        );

        let (_, narrow_left, _, _, narrow_kmin_y) = collect(300.0);
        let narrow_left = narrow_left.expect("narrow shortcut_row must render left label");
        let narrow_kmin_y = narrow_kmin_y.expect("narrow shortcut_row must render COMPACT keycaps");
        assert!(
            narrow_kmin_y >= narrow_left.bottom() - 0.5,
            "narrow keycaps ({:.1}) must stack cleanly below label ({:.1})",
            narrow_kmin_y,
            narrow_left.bottom()
        );
    }

    #[test]
    fn help_tip_icon_and_frame_titled_help_show_tooltip_on_hover_across_themes() {
        let mut icon_rect = Rect::NOTHING;
        let tip_text = "Explains the setting cleanly on hover without crowding.";

        for theme in ThemeId::ALL {
            let p = theme.palette();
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
            ctx.style_mut(|s| s.interaction.tooltip_delay = 0.0);

            let out1 = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460.0, 220.0))),
                    time: Some(1.0),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        frame_titled_help(ui, &p, "Sample card", None, Some("Card help tip"), false, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Setting");
                                icon_rect = help_tip_icon(ui, &p, tip_text).rect;
                            });
                        });
                    });
                },
            );
            let mut rest_texts = Vec::new();
            fn collect_t(s: &Shape, out: &mut Vec<String>) {
                match s {
                    Shape::Text(t) => out.push(t.galley.text().to_owned()),
                    Shape::Vec(v) => v.iter().for_each(|x| collect_t(x, out)),
                    _ => {}
                }
            }
            out1.shapes.iter().for_each(|c| collect_t(&c.shape, &mut rest_texts));
            assert!(
                !rest_texts.iter().any(|t| t.contains("without crowding")),
                "tooltip copy must stay hidden at rest on {:?}",
                theme
            );

            // Hover over the help icon and verify tooltip appears.
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460.0, 220.0))),
                    time: Some(2.0),
                    events: vec![egui::Event::PointerMoved(icon_rect.center())],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        frame_titled_help(ui, &p, "Sample card", None, Some("Card help tip"), false, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Setting");
                                let _ = help_tip_icon(ui, &p, tip_text);
                            });
                        });
                    });
                },
            );
            let out2 = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460.0, 220.0))),
                    time: Some(2.5),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        frame_titled_help(ui, &p, "Sample card", None, Some("Card help tip"), false, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Setting");
                                let _ = help_tip_icon(ui, &p, tip_text);
                            });
                        });
                    });
                },
            );
            let mut hover_texts = Vec::new();
            out2.shapes.iter().for_each(|c| collect_t(&c.shape, &mut hover_texts));
            let joined = hover_texts.join(" ");
            assert!(
                joined.contains("without crowding"),
                "hovering help_tip_icon must show tooltip on {:?}, got: {joined}",
                theme
            );
        }
    }

    #[test]
    fn segmented_control_supports_click_hover_keyboard_lock_disabled_and_compact_fallback() {
        let p = ThemeId::ClassicBlueprint.palette();
        let make_ctx = || {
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
            ctx
        };

        fn collect_rects(s: &Shape, out: &mut Vec<(Rect, Color32, Stroke)>) {
            match s {
                Shape::Rect(r) => out.push((r.rect, r.fill, r.stroke)),
                Shape::Vec(v) => v.iter().for_each(|x| collect_rects(x, out)),
                _ => {}
            }
        }
        fn collect_texts(s: &Shape, out: &mut Vec<(Rect, String, Color32)>) {
            match s {
                Shape::Text(t) => {
                    let color = t
                        .galley
                        .job
                        .sections
                        .first()
                        .map(|sec| sec.format.color)
                        .unwrap_or(t.override_text_color.unwrap_or(Color32::TRANSPARENT));
                    out.push((
                        Rect::from_min_size(t.pos, t.galley.size()),
                        t.galley.text().to_owned(),
                        color,
                    ));
                }
                Shape::Vec(v) => v.iter().for_each(|x| collect_texts(x, out)),
                _ => {}
            }
        }

        // 1. Wide (900 px): equal-width full_width=true + right-aligned full_width=false inside grouped_pref_row;
        //    hover + click (including re-clicking the active segment).
        let ctx = make_ctx();
        let levels = ["Very casual", "Casual", "Neutral", "Formal", "Excited"];
        let mut full_rect = Rect::NOTHING;
        let mut compact_bar_rect = Rect::NOTHING;
        let mut panel_right = 0.0_f32;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 400.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    panel_right = ui.max_rect().right();
                    let sr = segmented(ui, &p, "seg_full", &levels, None, 2, true, true);
                    full_rect = sr.response.rect;
                    grouped_pref_row(
                        ui,
                        &p,
                        "AI rewording",
                        Some("All apps"),
                        None,
                        p.muted,
                        |ui| {
                            let sr2 = segmented(
                                ui,
                                &p,
                                "seg_inline",
                                &["Keep words", "Tighten"],
                                None,
                                0,
                                false,
                                true,
                            );
                            compact_bar_rect = sr2.response.rect;
                        },
                    );
                });
            },
        );
        assert!(full_rect.height() >= 28.0, "full_width segmented height {} < 28", full_rect.height());
        assert!(full_rect.width() > 700.0, "full_width segmented did not fill width: {}", full_rect.width());
        assert!(compact_bar_rect.height() >= 28.0, "inline segmented height {} < 28", compact_bar_rect.height());
        assert!(
            compact_bar_rect.right() <= panel_right + 1.0,
            "right-aligned segmented overflowed right edge ({} > {})",
            compact_bar_rect.right(),
            panel_right
        );
        let mut texts = Vec::new();
        out.shapes.iter().for_each(|c| collect_texts(&c.shape, &mut texts));
        let level_centers: Vec<f32> = levels
            .iter()
            .map(|lbl| {
                texts
                    .iter()
                    .find(|(_, t, _)| t == lbl)
                    .unwrap_or_else(|| panic!("missing segment label {lbl}"))
                    .0
                    .center()
                    .x
            })
            .collect();
        let expected_step = full_rect.width() / levels.len() as f32;
        for w in level_centers.windows(2) {
            let gap = w[1] - w[0];
            assert!(
                (gap - expected_step).abs() < 2.0,
                "segments must be equal-width (gap {gap:.1} vs expected {expected_step:.1})"
            );
        }

        // Hover segment 3 ("Formal") and click active segment 2 ("Neutral").
        let seg_w = full_rect.width() / levels.len() as f32;
        let seg3_center = pos2(full_rect.left() + 3.5 * seg_w, full_rect.center().y);
        let seg2_center = pos2(full_rect.left() + 2.5 * seg_w, full_rect.center().y);
        let mut hovered_got = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 400.0))),
                events: vec![egui::Event::PointerMoved(seg3_center)],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let sr = segmented(ui, &p, "seg_full", &levels, None, 2, true, true);
                    hovered_got = sr.hovered;
                });
            },
        );
        assert_eq!(hovered_got, Some(3), "hovering segment 3 must report Some(3)");

        let mut clicked_active = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 400.0))),
                events: vec![
                    egui::Event::PointerMoved(seg2_center),
                    egui::Event::PointerButton {
                        pos: seg2_center,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: seg2_center,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let sr = segmented(ui, &p, "seg_full", &levels, None, 2, true, true);
                    clicked_active = sr.clicked;
                });
            },
        );
        assert_eq!(
            clicked_active,
            Some(2),
            "clicking active segment 2 must still return Some(2)"
        );

        // 2. Keyboard focus lock with neighboring focusable buttons: consecutive ArrowRight/ArrowLeft
        //    must stay locked on the segmented bar and clamp at 0 / len - 1 returning clicked: Some(new_idx).
        let kb_ctx = make_ctx();
        let three = ["One", "Two", "Three"];
        let mut selected_idx = 0usize;
        let run_kb = |ctx: &egui::Context, events: Vec<egui::Event>, sel: usize| -> (Option<usize>, bool, Id) {
            let mut got_clicked = None;
            let mut has_focus = false;
            let mut id_out = Id::NULL;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 300.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            let _ = ui.button("Before");
                            let sr = segmented(ui, &p, "seg_kb", &three, None, sel, false, true);
                            id_out = sr.response.id;
                            has_focus = sr.response.has_focus();
                            got_clicked = sr.clicked;
                            let _ = ui.button("After");
                        });
                    });
                },
            );
            (got_clicked, has_focus, id_out)
        };
        let (_, _, seg_id) = run_kb(&kb_ctx, vec![], selected_idx);
        kb_ctx.memory_mut(|m| m.request_focus(seg_id));
        // Frame to let focus settle and register set_focus_lock_filter.
        let (_, focused0, _) = run_kb(&kb_ctx, vec![], selected_idx);
        assert!(focused0, "segmented bar must hold keyboard focus");

        let key_ev = |key: egui::Key| {
            vec![egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        // ArrowRight: 0 -> 1 -> 2 -> clamp 2
        for expected in [1usize, 2, 2] {
            let (clk, focused, _) = run_kb(&kb_ctx, key_ev(egui::Key::ArrowRight), selected_idx);
            assert!(focused, "focus must stay locked on segmented bar across ArrowRight");
            assert_eq!(clk, Some(expected));
            selected_idx = expected;
        }
        // ArrowLeft: 2 -> 1 -> 0 -> clamp 0
        for expected in [1usize, 0, 0] {
            let (clk, focused, _) = run_kb(&kb_ctx, key_ev(egui::Key::ArrowLeft), selected_idx);
            assert!(focused, "focus must stay locked on segmented bar across ArrowLeft");
            assert_eq!(clk, Some(expected));
            selected_idx = expected;
        }

        // 3. Disabled segmented bar: selected segment renders in p.surface2 / p.muted (no accent border),
        //    and suppresses click, hover, and arrow keys.
        let dis_ctx = make_ctx();
        let mut dis_rect = Rect::NOTHING;
        let out_dis = dis_ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 200.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let sr = segmented(ui, &p, "seg_dis", &["Keep", "Remove"], None, 1, false, false);
                    dis_rect = sr.response.rect;
                });
            },
        );
        let mut dis_rects = Vec::new();
        let mut dis_texts = Vec::new();
        out_dis.shapes.iter().for_each(|c| {
            collect_rects(&c.shape, &mut dis_rects);
            collect_texts(&c.shape, &mut dis_texts);
        });
        assert!(
            dis_rects.iter().any(|(_, fill, stroke)| *fill == p.surface2 && stroke.color == p.segmented_track_stroke()),
            "disabled selected segment must paint p.surface2 fill with segmented_track_stroke border"
        );
        assert!(
            !dis_rects.iter().any(|(_, _, stroke)| stroke.color == p.accent),
            "disabled segmented bar must not paint accent stroke"
        );
        assert!(
            dis_texts.iter().any(|(_, t, c)| t == "Remove" && *c == p.muted),
            "disabled selected label must render in p.muted"
        );
        let mut dis_clk = None;
        let mut dis_hov = None;
        let _ = dis_ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 200.0))),
                events: vec![
                    egui::Event::PointerMoved(dis_rect.center()),
                    egui::Event::PointerButton {
                        pos: dis_rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: dis_rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let sr = segmented(ui, &p, "seg_dis", &["Keep", "Remove"], None, 1, false, false);
                    dis_clk = sr.clicked;
                    dis_hov = sr.hovered;
                });
            },
        );
        assert_eq!(dis_clk, None, "disabled segmented bar must suppress clicks");
        assert_eq!(dis_hov, None, "disabled segmented bar must suppress hover");

        // 4. Compact fallback (480 px at 1.6x zoom => 300 px logical width):
        //    - enabled falls back to bounded_combo (height >= 28.0, fits inside viewport)
        //    - disabled paints static non-dimmed pill (height >= 28.0, p.nav fill, p.segmented_track_stroke(), p.muted text, suppresses interaction)
        let cmp_ctx = make_ctx();
        let logical_w = 480.0 / 1.6;
        let mut en_rect = Rect::NOTHING;
        let mut dis_pill_rect = Rect::NOTHING;
        let mut dis_pill_clk = None;
        let mut dis_pill_hov = None;
        let out_cmp = cmp_ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(logical_w, 400.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let sr_en = segmented(ui, &p, "seg_cmp_en", &levels, None, 2, true, true);
                    en_rect = sr_en.response.rect;
                    let sr_dis = segmented(ui, &p, "seg_cmp_dis", &levels, None, 3, true, false);
                    dis_pill_rect = sr_dis.response.rect;
                    dis_pill_clk = sr_dis.clicked;
                    dis_pill_hov = sr_dis.hovered;
                });
            },
        );
        assert!(en_rect.height() >= 28.0, "compact enabled fallback height {} < 28", en_rect.height());
        assert!(en_rect.right() <= logical_w + 1.0, "compact enabled fallback clipped ({} > {})", en_rect.right(), logical_w);
        assert!(dis_pill_rect.height() >= 28.0, "compact disabled pill height {} < 28", dis_pill_rect.height());
        assert!(dis_pill_rect.right() <= logical_w + 1.0, "compact disabled pill clipped ({} > {})", dis_pill_rect.right(), logical_w);
        assert_eq!(dis_pill_clk, None);
        assert_eq!(dis_pill_hov, None);

        let mut cmp_rects = Vec::new();
        let mut cmp_texts = Vec::new();
        out_cmp.shapes.iter().for_each(|c| {
            collect_rects(&c.shape, &mut cmp_rects);
            collect_texts(&c.shape, &mut cmp_texts);
        });
        assert!(
            cmp_rects.iter().any(|(r, fill, stroke)| {
                (r.top() - dis_pill_rect.top()).abs() < 1.0
                    && *fill == p.nav
                    && stroke.color == p.segmented_track_stroke()
            }),
            "compact disabled fallback must paint non-dimmed static pill with p.nav fill and segmented_track_stroke"
        );
        assert!(
            cmp_texts.iter().any(|(r, t, c)| {
                r.center().y >= dis_pill_rect.top()
                    && r.center().y <= dis_pill_rect.bottom()
                    && t == "Formal"
                    && *c == p.muted
            }),
            "compact disabled pill must display selected label 'Formal' in non-dimmed p.muted"
        );
        // Verify clicking the disabled compact pill also suppresses interaction.
        let mut dis_pill_clk2 = None;
        let mut dis_pill_hov2 = None;
        let _ = cmp_ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(logical_w, 400.0))),
                events: vec![
                    egui::Event::PointerMoved(dis_pill_rect.center()),
                    egui::Event::PointerButton {
                        pos: dis_pill_rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: dis_pill_rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = segmented(ui, &p, "seg_cmp_en", &levels, None, 2, true, true);
                    let sr_dis = segmented(ui, &p, "seg_cmp_dis", &levels, None, 3, true, false);
                    dis_pill_clk2 = sr_dis.clicked;
                    dis_pill_hov2 = sr_dis.hovered;
                });
            },
        );
        assert_eq!(dis_pill_clk2, None, "compact disabled pill must suppress clicks");
        assert_eq!(dis_pill_hov2, None, "compact disabled pill must suppress hover");
    }

    #[test]
    fn brand_mark_caches_per_accent_and_updates_when_theme_changes() {
        let ctx = egui::Context::default();
        let cache_id = Id::new("draftr_brand_mark_tex");
        let run_brand_mark = |p: &Palette| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(120.0, 80.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        brand_mark(ui, p, 26.0);
                    });
                },
            );
            ctx.data(|d| d.get_temp::<([u8; 3], TextureHandle)>(cache_id))
                .expect("brand_mark should cache (accent, TextureHandle)")
        };

        let blue_p = ThemeId::ClassicBlueprint.palette();
        let (acc1, tex1) = run_brand_mark(&blue_p);
        let (acc2, tex2) = run_brand_mark(&blue_p);
        assert_eq!(acc1, [0x52, 0xa5, 0xff]);
        assert_eq!(acc2, acc1);
        assert_eq!(tex2.id(), tex1.id(), "same accent should reuse cached texture");

        let graphite_p = ThemeId::GraphiteDesk.palette();
        let (acc3, tex3) = run_brand_mark(&graphite_p);
        let (acc4, tex4) = run_brand_mark(&graphite_p);
        assert_eq!(acc3, [0xf4, 0x83, 0x3b]);
        assert_eq!(acc4, acc3);
        assert_ne!(tex3.id(), tex1.id(), "theme change should regenerate cached texture");
        assert_eq!(tex4.id(), tex3.id(), "second frame on new theme should reuse cached texture");
        assert_ne!(
            crate::mark::rgba(128, acc3, None),
            crate::mark::icon_rgba(128),
            "themed brand mark pixels must differ from untinted base icon"
        );
    }

    #[test]
    fn frame_titled_disclosure_exposes_button_widget_info_and_focus_ring() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts.families.insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        ctx.enable_accesskit();
        let p = ThemeId::ClassicBlueprint.palette();
        let mut open = false;
        let mut captured_id = None;

        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 220.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    captured_id = Some(ui.make_persistent_id(("frame_disclosure", "ftd_focus_test")));
                    frame_titled_disclosure(ui, &p, "ftd_focus_test", "Fine-tune", Some("Customized"), &mut open, |ui, _| {
                        ui.label("Body");
                    });
                });
            },
        );
        let toggle_id = captured_id.unwrap();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 220.0))),
                ..Default::default()
            },
            |ctx| {
                ctx.memory_mut(|m| m.request_focus(toggle_id));
                egui::CentralPanel::default().show(ctx, |ui| {
                    frame_titled_disclosure(ui, &p, "ftd_focus_test", "Fine-tune", Some("Customized"), &mut open, |ui, _| {
                        ui.label("Body");
                    });
                });
            },
        );
        let update = out.platform_output.accesskit_update.expect("accesskit update");
        let has_btn_node = update.nodes.iter().any(|(_, node)| {
            node.role() == egui::accesskit::Role::Button
                && node.label() == Some("Fine-tune")
        });
        assert!(has_btn_node, "frame_titled_disclosure must expose Button WidgetInfo for Fine-tune");

        let has_focus_stroke = out.shapes.iter().any(|clipped| {
            if let egui::Shape::Rect(r) = &clipped.shape {
                r.stroke.color == p.accent && (r.stroke.width - 2.0).abs() < 0.01
            } else {
                false
            }
        });
        assert!(has_focus_stroke, "focused frame_titled_disclosure must paint 2px accent focus ring");
    }

    #[test]
    fn icon_action_btn_renders_vector_refresh_accessible_label_tooltip_and_contrast() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.style_mut(|s| s.interaction.tooltip_delay = 0.0);
        let p = ThemeId::ClassicBlueprint.palette();
        let mut clicked = false;
        let mut btn_rect = Rect::NOTHING;

        let out1 = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 120.0))),
                time: Some(0.0),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let resp = icon_action_btn(ui, &p, Icon::Refresh, "Refresh local models", true);
                    btn_rect = resp.rect;
                    if resp.clicked() {
                        clicked = true;
                    }
                });
            },
        );
        assert!(!clicked);
        let update = out1.platform_output.accesskit_update.expect("accesskit update");
        assert!(
            update.nodes.iter().any(|(_, node)| {
                node.role() == egui::accesskit::Role::Button
                    && node.label() == Some("Refresh local models")
            }),
            "icon_action_btn must expose WidgetInfo Button label 'Refresh local models'"
        );
        // Hover to trigger tooltip and verify tooltip text renders.
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 120.0))),
                time: Some(0.1),
                events: vec![egui::Event::PointerMoved(btn_rect.center())],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = icon_action_btn(ui, &p, Icon::Refresh, "Refresh local models", true);
                });
            },
        );
        let hover_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 120.0))),
                time: Some(0.7),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = icon_action_btn(ui, &p, Icon::Refresh, "Refresh local models", true);
                });
            },
        );
        fn collect_texts(s: &Shape, out: &mut Vec<String>) {
            match s {
                Shape::Text(t) => out.push(t.galley.text().to_owned()),
                Shape::Vec(v) => v.iter().for_each(|x| collect_texts(x, out)),
                _ => {}
            }
        }
        let mut tip_texts = Vec::new();
        hover_out.shapes.iter().for_each(|c| collect_texts(&c.shape, &mut tip_texts));
        assert!(
            tip_texts.iter().any(|t| t.contains("Refresh local models")),
            "hovering icon_action_btn must show tooltip 'Refresh local models', got {tip_texts:?}"
        );

        let mut hovered_on_click = false;
        let mut down_on_click = false;
        for (idx, pressed) in [true, false].into_iter().enumerate() {
            let t = 1.0 + (idx as f64) * 0.05;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 120.0))),
                    time: Some(t),
                    events: vec![
                        egui::Event::PointerMoved(btn_rect.center()),
                        egui::Event::PointerButton {
                            pos: btn_rect.center(),
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let resp = icon_action_btn(ui, &p, Icon::Refresh, "Refresh local models", true);
                        hovered_on_click |= resp.hovered();
                        down_on_click |= resp.is_pointer_button_down_on();
                        if resp.clicked() {
                            clicked = true;
                        }
                    });
                },
            );
        }
        assert!(
            clicked,
            "enabled icon_action_btn must emit clicked() (rect={btn_rect:?}, hovered={hovered_on_click}, down={down_on_click})"
        );

        // Disabled button stays non-clickable.
        let mut dis_clicked = false;
        let dis_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 120.0))),
                events: vec![
                    egui::Event::PointerMoved(btn_rect.center()),
                    egui::Event::PointerButton {
                        pos: btn_rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let resp = icon_action_btn(ui, &p, Icon::Refresh, "Refresh local models", false);
                    assert!(!resp.enabled());
                    if resp.clicked() {
                        dis_clicked = true;
                    }
                });
            },
        );
        assert!(!dis_clicked, "disabled icon_action_btn must not fire clicked()");
        let _ = dis_out;

        for theme in ThemeId::ALL {
            let tp = theme.palette();
            for (hovered, enabled) in [(false, true), (true, true), (false, false)] {
                let (fg, fill, _) = icon_action_btn_colors(&tp, hovered, enabled);
                let ratio = crate::theme::contrast_ratio(fg, fill);
                assert!(
                    ratio >= 4.5,
                    "{}: icon_action_btn contrast (hovered={hovered}, enabled={enabled}) = {ratio:.2} (< 4.5)",
                    theme.label()
                );
            }
        }
    }

    #[test]
    fn sculpted_themes_paint_contour_ridges_instead_of_orthogonal_grid() {
        fn count_vector_art(shape: &egui::Shape) -> usize {
            match shape {
                egui::Shape::Path(_) | egui::Shape::LineSegment { .. } | egui::Shape::Circle(_) => 1,
                egui::Shape::Vec(v) => v.iter().map(count_vector_art).sum(),
                _ => 0,
            }
        }
        fn count_meshes(shape: &egui::Shape) -> usize {
            match shape {
                egui::Shape::Mesh(_) => 1,
                egui::Shape::Vec(v) => v.iter().map(count_meshes).sum(),
                _ => 0,
            }
        }
        let ctx = egui::Context::default();
        for theme in ThemeId::CURATED {
            let p = theme.palette();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 500.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let full = ui.max_rect();
                        paint_canvas_grid(ui.painter(), full, &p);
                        // Also verify zero panic/hang on empty, non-finite, and tiny rects.
                        paint_canvas_grid(ui.painter(), Rect::NOTHING, &p);
                        paint_canvas_grid(ui.painter(), Rect::EVERYTHING, &p);
                        paint_canvas_grid(ui.painter(), Rect::from_min_size(Pos2::ZERO, vec2(24.0, 18.0)), &p);
                    });
                },
            );
            let mesh_count: usize = out.shapes.iter().map(|cs| count_meshes(&cs.shape)).sum();
            let vector_count: usize = out.shapes.iter().map(|cs| count_vector_art(&cs.shape)).sum();
            assert!(
                mesh_count >= 1,
                "{}: expected cached GPU material/motif mesh (>= 1), got {mesh_count}",
                theme.label()
            );
            assert!(
                vector_count >= 12,
                "{}: expected rich on-brand vector studio artwork (>= 12 shapes), got {vector_count}",
                theme.label()
            );

            let craft_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 560.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let nav_r = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 520.0));
                        paint_nav_backdrop(ui.painter(), nav_r, &p);
                        paint_nav_backdrop(ui.painter(), Rect::NOTHING, &p);
                        let lan_r = Rect::from_min_size(pos2(220.0, 20.0), vec2(320.0, 128.0));
                        paint_tactile_lantern_craft(ui.painter(), lan_r, &p);
                        paint_tactile_lantern_craft(ui.painter(), Rect::NOTHING, &p);
                        let sw_r = Rect::from_min_size(pos2(220.0, 180.0), vec2(78.0, 54.0));
                        paint_shader_jewel(ui.painter(), sw_r, theme, true, false, &p);
                        paint_shader_jewel(ui.painter(), Rect::NOTHING, theme, false, false, &p);
                        paint_shader_jewel(ui.painter(), Rect::EVERYTHING, theme, false, false, &p);
                        paint_shader_jewel(
                            ui.painter(),
                            Rect::from_min_size(pos2(0.0, 0.0), vec2(4.0, 4.0)),
                            theme,
                            false,
                            false,
                            &p,
                        );
                    });
                },
            );
            assert!(card_3d_bevel_shapes(&p, Rect::EVERYTHING, None).is_empty());
            assert!(dual_card_shadows(&p, Rect::EVERYTHING, CornerRadius::same(8))
                .iter()
                .all(|s| matches!(s, Shape::Noop)));
            let craft_meshes: usize = craft_out.shapes.iter().map(|cs| count_meshes(&cs.shape)).sum();
            let craft_vecs: usize = craft_out.shapes.iter().map(|cs| count_vector_art(&cs.shape)).sum();
            assert!(
                craft_meshes >= 2,
                "{}: expected GPU material grain on nav + lantern (>= 2), got {craft_meshes}",
                theme.label()
            );
            assert!(
                craft_vecs >= 12,
                "{}: expected on-brand vector craft on nav + lantern + swatch (>= 12), got {craft_vecs}",
                theme.label()
            );
            let sample_card = Rect::from_min_size(pos2(20.0, 20.0), vec2(420.0, 140.0));
            assert!(
                tactile_card_craft_shapes(&p, sample_card, false).is_empty(),
                "{}: secondary cards must stay uncluttered (no corner caliper ticks)",
                theme.label()
            );
            assert!(
                tactile_card_craft_shapes(&p, sample_card, true).len() >= 12,
                "{}: Hero Console must paint internal micro-grid & right-bezel D-compass arcs",
                theme.label()
            );
        }
    }

    #[test]
    fn report_issue_icon_keeps_exclamation_clear_of_bubble_walls_across_sizes() {
        fn inspect_shapes(
            shape: &egui::Shape,
            bubble_paths: &mut Vec<(Vec<Pos2>, f32)>,
            segments: &mut Vec<([Pos2; 2], f32)>,
            circles: &mut Vec<(Pos2, f32)>,
        ) {
            match shape {
                egui::Shape::Path(path) => {
                    if path.closed && path.points.len() >= 10 {
                        bubble_paths.push((path.points.clone(), path.stroke.width));
                    }
                }
                egui::Shape::LineSegment { points, stroke } => {
                    segments.push((*points, stroke.width));
                }
                egui::Shape::Circle(c) => {
                    circles.push((c.center, c.radius));
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        inspect_shapes(s, bubble_paths, segments, circles);
                    }
                }
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let p = ThemeId::AtelierObsidian.palette();
        for size in [14.0_f32, 16.0, 20.0, 48.0] {
            let mut bubble_paths = Vec::new();
            let mut segments = Vec::new();
            let mut circles = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(120.0, 120.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(size, size));
                        draw_icon(ui.painter(), rect, Icon::ReportIssue, p.fg);
                    });
                },
            );
            for clipped in &out.shapes {
                inspect_shapes(&clipped.shape, &mut bubble_paths, &mut segments, &mut circles);
            }
            assert_eq!(bubble_paths.len(), 1, "size={size}: expected 1 closed bubble path");
            assert_eq!(segments.len(), 1, "size={size}: expected 1 exclamation stem segment");
            assert_eq!(circles.len(), 1, "size={size}: expected 1 exclamation dot circle");

            let (pts, bubble_sw) = &bubble_paths[0];
            let ([stem_a, stem_b], _stem_sw) = segments[0];
            let (dot_center, dot_r) = circles[0];

            let bubble_top = pts.iter().map(|pt| pt.y).fold(f32::INFINITY, f32::min);
            // Main bottom wall is the horizontal floor above the pointer tail.
            let max_y = pts.iter().map(|pt| pt.y).fold(f32::NEG_INFINITY, f32::max);
            let bubble_floor = pts
                .iter()
                .map(|pt| pt.y)
                .filter(|&y| (max_y - y) > 0.5)
                .fold(f32::NEG_INFINITY, f32::max);

            let inner_top = bubble_top + bubble_sw * 0.5;
            let inner_floor = bubble_floor - bubble_sw * 0.5;
            let stem_top = stem_a.y.min(stem_b.y);
            let stem_bot = stem_a.y.max(stem_b.y);
            let dot_top = dot_center.y - dot_r;
            let dot_bot = dot_center.y + dot_r;

            let top_gap = stem_top - inner_top;
            let mid_gap = dot_top - stem_bot;
            let bot_gap = inner_floor - dot_bot;

            let min_expected = if size >= 16.0 { 1.15 } else { 0.95 };
            assert!(
                top_gap >= min_expected,
                "size={size}: top_gap={top_gap:.3} < {min_expected} (stem touches top of bubble)"
            );
            assert!(
                mid_gap >= min_expected,
                "size={size}: mid_gap={mid_gap:.3} < {min_expected} (dot touches stem)"
            );
            assert!(
                bot_gap >= min_expected,
                "size={size}: bot_gap={bot_gap:.3} < {min_expected} (dot touches bottom of bubble)"
            );
        }

        for theme in ThemeId::ALL {
            let tp = theme.palette();
            let card_bg = tp.card_composite_bg();
            for hovered in [false, true] {
                let (fg, fill, _) = report_icon_btn_colors(&tp, card_bg, hovered);
                let ratio = crate::theme::contrast_ratio(fg, fill);
                assert!(
                    ratio >= 4.5,
                    "{}: report_icon_btn contrast (hovered={hovered}) = {ratio:.2} (< 4.5)",
                    theme.label()
                );
            }
        }
    }
}
