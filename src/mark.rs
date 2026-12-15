//! Draftr app mark and state-tinted system tray icon rendering.

use image::imageops::FilterType;
use image::ImageFormat;
use std::sync::OnceLock;

/// Embedded 512x512 transparent rounded-squircle Draftr hero icon (Option B Blueprint with subtle micro-grid).
pub const ICON_PNG: &[u8] = include_bytes!("../assets/draftr-icon.png");

/// Embedded 512x512 transparent rounded-squircle Draftr small icon (clean solid tile for <= 32px OS/tray sizes).
pub const ICON_SMALL_PNG: &[u8] = include_bytes!("../assets/draftr-icon-small.png");

/// Idle Blueprint Cobalt accent color matching the tall center bar and D arc.
pub const IDLE: [u8; 3] = [0x52, 0xA5, 0xFF];

static BASE_ICON: OnceLock<image::RgbaImage> = OnceLock::new();
static BASE_ICON_SMALL: OnceLock<image::RgbaImage> = OnceLock::new();

fn base_icon() -> &'static image::RgbaImage {
    BASE_ICON.get_or_init(|| {
        image::load_from_memory_with_format(ICON_PNG, ImageFormat::Png)
            .expect("decode embedded Draftr hero icon PNG")
            .to_rgba8()
    })
}

fn base_icon_small() -> &'static image::RgbaImage {
    BASE_ICON_SMALL.get_or_init(|| {
        image::load_from_memory_with_format(ICON_SMALL_PNG, ImageFormat::Png)
            .expect("decode embedded Draftr small icon PNG")
            .to_rgba8()
    })
}

/// Resized straight-alpha Draftr icon pixels at `size x size`.
/// Uses the clean solid tile for `size <= 32` and the micro-grid hero tile for `size > 32`.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    if size == 0 {
        return Vec::new();
    }
    let base = if size <= 32 {
        base_icon_small()
    } else {
        base_icon()
    };
    if base.width() == size && base.height() == size {
        return base.as_raw().clone();
    }
    image::imageops::resize(base, size, size, FilterType::Triangle).into_raw()
}

pub fn theme_accent(theme: crate::theme::ThemeId) -> [u8; 3] {
    let [red, green, blue, _] = theme.palette().accent.to_srgba_unmultiplied();
    [red, green, blue]
}

pub fn window_icon(theme: crate::theme::ThemeId) -> std::sync::Arc<eframe::egui::IconData> {
    let size = 256;
    std::sync::Arc::new(eframe::egui::IconData {
        rgba: rgba(size, theme_accent(theme), None),
        width: size,
        height: size,
    })
}

/// Straight-alpha pixels with a theme tint and an optional tray status dot.
pub fn rgba(size: u32, accent: [u8; 3], badge: Option<[u8; 3]>) -> Vec<u8> {
    let mut pixels = icon_rgba(size);
    if size == 0 {
        return pixels;
    }
    if accent != IDLE {
        tint_accent(&mut pixels, accent);
    }
    if let Some(color) = badge {
        draw_badge(&mut pixels, size, color);
    }
    pixels
}

fn tint_accent(pixels: &mut [u8], color: [u8; 3]) {
    let target_max = f32::from(color[0].max(color[1]).max(color[2])).max(1.0);
    let target_norm = color.map(|c| f32::from(c) / target_max);

    for px in pixels.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            continue;
        }
        // Recolor bright cobalt accent pixels (#52A5FF center bar & D arc) while leaving the
        // dark blueprint tile (#0E1E38-#081222), hairline rim (#2B4E80, B=128), and ivory bars (#F2F6FC) intact.
        let blue_excess = (f32::from(px[2]) - f32::from(px[0]) - 50.0) / 80.0;
        let bright_gate = (f32::from(px[2]) - 132.0) / 50.0;
        let w = blue_excess.clamp(0.0, 1.0) * bright_gate.clamp(0.0, 1.0);
        if w <= 0.01 {
            continue;
        }
        let lum = 0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]);
        let strength = w * 0.92;
        let scale = lum.max(96.0) * 1.15;
        for i in 0..3 {
            let tinted = (scale * target_norm[i]).min(255.0);
            let orig = f32::from(px[i]);
            px[i] = (orig * (1.0 - strength) + tinted * strength)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
}

fn draw_badge(pixels: &mut [u8], size: u32, color: [u8; 3]) {
    let r = (size as f32 * 0.21).max(3.0);
    let cx = size as f32 - r - 0.5;
    let cy = size as f32 - r - 0.5;
    let border = r + 1.4;
    for y in 0..size {
        for x in 0..size {
            let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            if d <= border {
                let idx = ((y * size + x) * 4) as usize;
                if d <= r - 0.4 {
                    pixels[idx] = color[0];
                    pixels[idx + 1] = color[1];
                    pixels[idx + 2] = color[2];
                    pixels[idx + 3] = 255;
                } else {
                    let edge = ((border - d) / 1.4).clamp(0.0, 1.0);
                    let dark = 24.0_f32;
                    let fill = if d < r + 0.3 { 1.0 } else { edge };
                    for i in 0..3 {
                        let bg = f32::from(pixels[idx + i]);
                        let fg = if d <= r + 0.1 {
                            f32::from(color[i])
                        } else {
                            dark
                        };
                        pixels[idx + i] =
                            (bg * (1.0 - fill) + fg * fill).round().clamp(0.0, 255.0) as u8;
                    }
                    pixels[idx + 3] = pixels[idx + 3].max((edge * 255.0).round() as u8);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_icon_preserves_the_mark_and_draws_status_separately_from_the_theme() {
        let recording = [0xe5, 0x48, 0x4d];
        let idle_16 = rgba(16, IDLE, None);
        let rec_16 = rgba(16, IDLE, Some(recording));
        assert_eq!(idle_16.len(), 16 * 16 * 4);
        assert_eq!(rec_16.len(), 16 * 16 * 4);
        assert!(idle_16[3] < 160);
        assert!(rec_16[3] < 160);

        // Tile corner stays transparent; dark blueprint interior stays dark navy across states.
        let idle_32 = rgba(32, IDLE, None);
        let themed_32 = rgba(32, recording, None);
        let rec_32 = rgba(32, IDLE, Some(recording));
        assert!(idle_32[3] < 8);
        let shell_px = (4 * 32 + 4) * 4;
        assert!(idle_32[shell_px + 3] > 200);
        assert_eq!(
            &themed_32[shell_px..shell_px + 4],
            &idle_32[shell_px..shell_px + 4]
        );

        // Ivory flanking bars stay bright ivory untouched during recoloring.
        let ivory_idx = (0..(32 * 32))
            .map(|i| i * 4)
            .find(|&idx| {
                idle_32[idx + 3] == 255
                    && idle_32[idx] > 220
                    && idle_32[idx + 1] > 220
                    && idle_32[idx + 2] > 220
            })
            .expect("idle draftr icon should contain ivory flanking bar pixels");
        assert_eq!(
            &themed_32[ivory_idx..ivory_idx + 4],
            &idle_32[ivory_idx..ivory_idx + 4]
        );

        // Only the theme changes the cobalt mark. Recording adds a colored dot.
        let cobalt_idx = (0..(32 * 32))
            .map(|i| i * 4)
            .find(|&idx| {
                idle_32[idx + 3] == 255
                    && idle_32[idx + 2] > 210
                    && idle_32[idx + 2] > idle_32[idx].saturating_add(130)
            })
            .expect("idle draftr icon should contain cobalt accent pixels");
        assert!(themed_32[cobalt_idx] > themed_32[cobalt_idx + 2].saturating_add(40));
        assert_eq!(
            &rec_32[cobalt_idx..cobalt_idx + 4],
            &idle_32[cobalt_idx..cobalt_idx + 4]
        );
        let badge_center = (24 * 32 + 24) * 4;
        assert_eq!(&rec_32[badge_center..badge_center + 3], &recording);
        assert_ne!(&themed_32[badge_center..badge_center + 3], &recording);

        // Hero icon (>32px) includes subtle tile grid difference compared to small clean icon.
        let hero_128 = icon_rgba(128);
        assert_eq!(hero_128.len(), 128 * 128 * 4);
    }
}
