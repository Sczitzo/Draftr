//! Offline release media. Decode one frame at a time and drop it on close.
use crate::release_notes::{HighlightVisual, ReleaseEntry};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::{codecs::png::PngDecoder, AnimationDecoder};
use std::io::Cursor;

const KEYS: &[u8] = include_bytes!("../../assets/whats-new/dictation-keys.png");
const SETUP: &[u8] = include_bytes!("../../assets/whats-new/live-setup.png");
const UPDATES: &[u8] = include_bytes!("../../assets/whats-new/app-updates.png");
const LIBRARY: &[u8] = include_bytes!("../../assets/whats-new/update-library.png");
const MCP: &[u8] = include_bytes!("../../assets/whats-new/mcp-test.png");
const COMPACT: &[u8] = include_bytes!("../../assets/whats-new/drag-only.png");
const DODGE: &[u8] = include_bytes!("../../assets/whats-new/classic-dodge.png");
const CHASE: &[u8] = include_bytes!("../../assets/whats-new/chase.png");
const TIMER: &[u8] = include_bytes!("../../assets/whats-new/delay.png");
const CONTROLS: &[u8] = include_bytes!("../../assets/whats-new/controls.png");

#[derive(Default)]
pub(super) struct Library {
    pub entry: Option<&'static ReleaseEntry>,
    pub browsing: bool,
    pub player: Player,
}

impl Library {
    pub fn selected(&self) -> &'static ReleaseEntry {
        self.entry.unwrap_or_else(crate::release_notes::current)
    }
}

#[derive(Default)]
pub(super) struct Player {
    scene: Option<HighlightVisual>,
    texture: Option<TextureHandle>,
    frames: Option<image::Frames<'static>>,
    next: f64,
    pub playing: bool,
}

fn frames() -> Option<image::Frames<'static>> {
    Some(
        PngDecoder::new(Cursor::new(CHASE))
            .ok()?
            .apng()
            .ok()?
            .into_frames(),
    )
}

impl Player {
    pub fn draw(&mut self, ui: &egui::Ui, rect: egui::Rect, scene: HighlightVisual, animate: bool) {
        let ctx = ui.ctx();
        if self.scene != Some(scene) {
            *self = Self {
                scene: Some(scene),
                playing: animate && scene == HighlightVisual::LanternChase,
                ..Default::default()
            };
        }
        let now = ctx.input(|i| i.time);
        let moving = self.playing && crate::ui::main_window_visible(ctx);
        if self.texture.is_none() || (moving && now >= self.next) {
            let image = if scene == HighlightVisual::LanternChase {
                let next = self.frames.as_mut().and_then(|f| f.next()).or_else(|| {
                    self.frames = frames();
                    self.frames.as_mut()?.next()
                });
                next.and_then(Result::ok).map(|f| {
                    let (n, d) = f.delay().numer_denom_ms();
                    self.next = now + (n as f64 / d as f64).max(20.0) / 1000.0;
                    f.into_buffer()
                })
            } else {
                image::load_from_memory(match scene {
                    HighlightVisual::DictationKeys => KEYS,
                    HighlightVisual::LiveSetup => SETUP,
                    HighlightVisual::AppUpdates => UPDATES,
                    HighlightVisual::UpdateLibrary => LIBRARY,
                    HighlightVisual::McpTest => MCP,
                    HighlightVisual::CompactLantern => COMPACT,
                    HighlightVisual::ClassicDodge => DODGE,
                    HighlightVisual::AssistantDelay => TIMER,
                    _ => CONTROLS,
                })
                .ok()
                .map(|img| img.into_rgba8())
            };
            if let Some(rgba) = image {
                let pixels = ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    &rgba,
                );
                if let Some(texture) = &mut self.texture {
                    texture.set(pixels, TextureOptions::LINEAR);
                } else {
                    self.texture =
                        Some(ctx.load_texture("release_demo", pixels, TextureOptions::LINEAR));
                }
            } else {
                self.playing = false;
            }
        }
        if moving {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (self.next - now).clamp(0.001, 0.1),
            ));
        }
        if let Some(texture) = &self.texture {
            egui::Image::new(texture)
                .corner_radius(10)
                .paint_at(ui, rect);
            if scene == HighlightVisual::AssistantDelay {
                let tail = rect.left_center() + egui::vec2(rect.width() * 0.427, 0.0);
                ui.painter().arrow(
                    tail,
                    egui::vec2(rect.width() * 0.054, 0.0),
                    egui::Stroke::new(1.8_f32, egui::Color32::WHITE),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archived_control_captures_match_their_display_ratios() {
        for (bytes, size) in [(KEYS, (958, 471)), (SETUP, (1030, 327)),
                              (UPDATES, (958, 230)), (LIBRARY, (282, 117)), (MCP, (367, 117))] {
            assert_eq!(image::load_from_memory(bytes).unwrap().into_rgba8().dimensions(), size);
        }
    }

    #[test]
    fn compact_card_and_dodge_show_distinct_native_views() {
        let card = image::load_from_memory(COMPACT).unwrap().into_rgba8();
        let gear = image::load_from_memory(DODGE).unwrap().into_rgba8();
        assert_eq!(card.dimensions(), (567, 252));
        assert_eq!(card.dimensions(), gear.dimensions());
        assert_ne!(card, gear);
    }

    #[test]
    fn clip_shows_motion_and_options_and_has_a_static_poster() {
        let mut clip = frames().unwrap().map(|f| f.unwrap().into_buffer());
        let first = clip.next().unwrap();
        assert_eq!(
            first,
            image::load_from_memory(CONTROLS).unwrap().into_rgba8()
        );
        assert_eq!(first.dimensions(), (960, 364));
        let moved = clip.nth(41).unwrap();
        let gear = clip.nth(47).unwrap();
        assert_ne!(first.get_pixel(280, 150), moved.get_pixel(280, 150));
        assert_ne!(moved, gear);
        assert_eq!(clip.count(), 29);
        assert_eq!(image::load_from_memory(TIMER).unwrap().width(), 834);
    }
}
