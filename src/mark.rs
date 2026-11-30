//! Keywick app mark and state-tinted system tray icon rendering.

use image::imageops::FilterType;
use image::ImageFormat;
use std::sync::OnceLock;

/// Embedded 512x512 transparent rounded-keycap Keywick icon (Combo 2).
pub const ICON_PNG: &[u8] = include_bytes!("../assets/keywick-icon.png");

/// Idle flame accent color (warm molten tangerine matching the Keywick keycap icon).
pub const IDLE: [u8; 3] = [0xFF, 0x8C, 0x1A];

static BASE_ICON: OnceLock<image::RgbaImage> = OnceLock::new();

fn base_icon() -> &'static image::RgbaImage {
    BASE_ICON.get_or_init(|| {
        image::load_from_memory_with_format(ICON_PNG, ImageFormat::Png)
            .expect("decode embedded Keywick icon PNG")
            .to_rgba8()
    })
}

/// Resized straight-alpha Keywick icon pixels at `size x size`.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    if size == 0 {
        return Vec::new();
    }
    let base = base_icon();
    if base.width() == size && base.height() == size {
        return base.as_raw().clone();
    }
    image::imageops::resize(base, size, size, FilterType::Triangle).into_raw()
}

/// Straight-alpha Keywick icon pixels at `size x size`, recolored for tray/window status.
pub fn rgba(size: u32, color: [u8; 3]) -> Vec<u8> {
    let mut pixels = icon_rgba(size);
    if size == 0 || color == IDLE {
        return pixels;
    }

    let is_grey = color == [0x8E, 0x88, 0x80];
    let target_max = f32::from(color[0].max(color[1]).max(color[2])).max(1.0);
    let target_norm = color.map(|c| f32::from(c) / target_max);

    for px in pixels.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            continue;
        }
        let warmth = (f32::from(px[0]) - f32::from(px[2]) - 18.0) / 110.0;
        let w = warmth.clamp(0.0, 1.0);
        if w <= 0.01 {
            continue;
        }
        let lum = 0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]);
        let strength = if is_grey { w } else { w * 0.92 };
        let scale = if is_grey { lum * 0.95 } else { lum.max(96.0) * 1.15 };
        for i in 0..3 {
            let tinted = (scale * target_norm[i]).min(255.0);
            let orig = f32::from(px[i]);
            px[i] = (orig * (1.0 - strength) + tinted * strength)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }

    // Add a crisp state dot in the bottom-right corner on small tray icons for Recording / Working.
    if size <= 48 && !is_grey {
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
                            let fg = if d <= r + 0.1 { f32::from(color[i]) } else { dark };
                            pixels[idx + i] = (bg * (1.0 - fill) + fg * fill).round().clamp(0.0, 255.0) as u8;
                        }
                        pixels[idx + 3] = pixels[idx + 3].max((edge * 255.0).round() as u8);
                    }
                }
            }
        }
    }

    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_icon_keeps_its_mark_and_recolors_glyph_when_tray_state_changes() {
        let recording = [0xe5, 0x48, 0x4d];
        let idle_16 = rgba(16, IDLE);
        let rec_16 = rgba(16, recording);
        assert_eq!(idle_16.len(), 16 * 16 * 4);
        assert_eq!(rec_16.len(), 16 * 16 * 4);
        assert!(idle_16[3] < 160);
        assert!(rec_16[3] < 160);

        // Keycap corner interior near top-left edge stays dark smoked glass across states.
        let idle_32 = rgba(32, IDLE);
        let rec_32 = rgba(32, recording);
        assert!(idle_32[3] < 8);
        let shell_px = (6 * 32 + 6) * 4;
        assert!(idle_32[shell_px + 3] > 200);
        assert_eq!(&rec_32[shell_px..shell_px + 4], &idle_32[shell_px..shell_px + 4]);

        // Warm flame pixels shift toward active recording red while preserving full opacity.
        let warm_idx = (0..(32 * 32))
            .map(|i| i * 4)
            .find(|&idx| idle_32[idx + 3] == 255 && idle_32[idx] > idle_32[idx + 2].saturating_add(100))
            .expect("idle keywick icon should contain warm flame pixels");
        assert!(rec_32[warm_idx] > rec_32[warm_idx + 1] + 20);
        assert!(rec_32[warm_idx + 1] < idle_32[warm_idx + 1]);
    }
}
