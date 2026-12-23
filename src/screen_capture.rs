//! On-demand, zero-disk, pure-Rust Win32 screen capture for Screen Assistant.
//!
//! Captures the active window (or full monitor) strictly when triggered, converts to downscaled
//! RGB JPEG bytes in RAM for fast vision uploads, and releases all GDI handles deterministically via RAII guards.

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};

pub(crate) const MAX_CAPTURE_EDGE: u32 = 1024;
pub(crate) const FALLBACK_CAPTURE_EDGE: u32 = 768;
pub(crate) const MAX_IMAGE_BYTES: usize = 512 * 1024;
const JPEG_QUALITY: u8 = 82;
pub(crate) const MAX_CAPTURE_PIXELS: usize = 64_000_000;
const SRCCOPY_ROP: u32 = 0x00CC_0020;
const CAPTUREBLT_ROP: u32 = 0x4000_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CaptureRect {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

impl CaptureRect {
    pub(crate) fn dimensions(self) -> Option<(u32, u32)> {
        let w = self.right.saturating_sub(self.left);
        let h = self.bottom.saturating_sub(self.top);
        if w <= 0 || h <= 0 {
            return None;
        }
        Some((w as u32, h as u32))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CapturePlan {
    pub(crate) rect: CaptureRect,
    pub(crate) pw_rect: CaptureRect,
    pub(crate) scope_label: &'static str,
    pub(crate) try_print_window: bool,
}

/// Resolve the capture rectangle and strategy while strictly enforcing the `"Active window"`
/// privacy boundary: never silently escalate to `"Full monitor"` when `full_monitor == false`.
pub(crate) fn resolve_capture_plan(
    full_monitor: bool,
    win_pair: Option<(CaptureRect, CaptureRect)>,
    monitor: CaptureRect,
) -> Result<CapturePlan, String> {
    if full_monitor {
        monitor
            .dimensions()
            .ok_or_else(|| "Windows reported an empty monitor capture area.".to_owned())?;
        return Ok(CapturePlan {
            rect: monitor,
            pw_rect: monitor,
            scope_label: "Full monitor",
            try_print_window: false,
        });
    }
    let Some((ext_rect, full_rect)) = win_pair else {
        return Err(
            "No active window to capture. Focus another window and press your Screen Assistant hotkey, or switch Capture scope to Full monitor in Settings → General → Screen Assistant."
                .into(),
        );
    };
    ext_rect
        .dimensions()
        .ok_or_else(|| "Active window capture area was empty.".to_owned())?;
    full_rect
        .dimensions()
        .ok_or_else(|| "Active window frame bounds were empty.".to_owned())?;
    Ok(CapturePlan {
        rect: ext_rect,
        pw_rect: full_rect,
        scope_label: "Active window",
        try_print_window: true,
    })
}

pub(crate) const COVERED_WINDOW_ERROR: &str = "Another window is covering this one. Move it and try again.";
pub(crate) const MOVED_WINDOW_ERROR: &str = "The window moved or closed while Draftr was copying it. Try again.";

/// Whether any window above the target would show up in a copy of the target's part of the screen.
/// Ignores shared borders and tiny helper windows, which are too small to show anything private.
pub(crate) fn is_covered(target: CaptureRect, above: &[CaptureRect]) -> bool {
    above.iter().any(|w| {
        let overlap = CaptureRect {
            left: w.left.max(target.left),
            top: w.top.max(target.top),
            right: w.right.min(target.right),
            bottom: w.bottom.min(target.bottom),
        };
        overlap.dimensions().is_some_and(|(w, h)| w.min(h) >= 8 && w.max(h) >= 32)
    })
}

/// Choose the `BitBlt` raster op: omit `CAPTUREBLT` on `"Active window"` fallback so layered
/// notification toasts, floating overlays, and Lantern are excluded from active-window crops.
pub(crate) const fn bitblt_rop_for_scope(try_print_window: bool) -> u32 {
    if try_print_window {
        SRCCOPY_ROP
    } else {
        SRCCOPY_ROP | CAPTUREBLT_ROP
    }
}

pub(crate) fn checked_bgra_buffer_len(width: u32, height: u32) -> Result<usize, String> {
    if width == 0 || height == 0 {
        return Err("Captured screenshot had zero dimensions.".into());
    }
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .filter(|&px| px <= MAX_CAPTURE_PIXELS)
        .ok_or_else(|| "Captured screenshot dimensions exceeded the safety limit.".to_owned())?;
    pixels
        .checked_mul(4)
        .ok_or_else(|| "Captured screenshot buffer size overflowed.".to_owned())
}

#[derive(Clone, Debug)]
pub struct CapturedScreen {
    pub image_bytes: Vec<u8>,
    pub mime_type: &'static str,
    pub scope_label: String,
}

/// Compute aspect-ratio-preserving dimensions bounded by `max_edge`, returning `(w, h)` unchanged
/// when both sides are already `<= max_edge`. Clamps each output dimension to at least `1`.
pub(crate) fn compute_scaled_size(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    let w = w.max(1);
    let h = h.max(1);
    let max_edge = max_edge.max(1);
    let longest = w.max(h);
    if longest <= max_edge {
        return (w, h);
    }
    let scale = max_edge as f64 / longest as f64;
    let new_w = ((w as f64 * scale).round() as u32).clamp(1, max_edge);
    let new_h = ((h as f64 * scale).round() as u32).clamp(1, max_edge);
    (new_w, new_h)
}

/// Convert a tight 32-bit BGRA buffer (`[B, G, R, X]`) to 24-bit RGB (`[R, G, B]`).
pub(crate) fn bgra_to_rgb(bgra: &[u8]) -> Vec<u8> {
    let pixel_count = bgra.len() / 4;
    let mut rgb = Vec::with_capacity(pixel_count * 3);
    for px in bgra.as_chunks::<4>().0 {
        rgb.push(px[2]);
        rgb.push(px[1]);
        rgb.push(px[0]);
    }
    rgb
}

/// Sample up to 256 evenly spaced RGB pixels and return `true` when every sampled pixel is pure
/// black (`0, 0, 0`), indicating a blank GPU-rendered `PrintWindow` capture that needs fallback.
pub(crate) fn is_mostly_black_rgb(rgb: &[u8]) -> bool {
    let pixel_count = rgb.len() / 3;
    if pixel_count == 0 {
        return true;
    }
    let samples = pixel_count.min(256);
    let step = (pixel_count / samples).max(1);
    for idx in (0..pixel_count).step_by(step).take(samples) {
        let base = idx * 3;
        if rgb[base] != 0 || rgb[base + 1] != 0 || rgb[base + 2] != 0 {
            return false;
        }
    }
    true
}

fn encode_rgb_jpeg(img: &image::RgbImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    JpegEncoder::new_with_quality(&mut buf, quality)
        .write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgb8)
        .map_err(|e| format!("Failed to encode screenshot JPEG: {e}"))?;
    Ok(buf)
}

/// Crop a tight 24-bit RGB buffer (`src_w × src_h`) to `(x, y, dst_w, dst_h)`. Returns `None` if
/// the requested sub-rectangle is empty or exceeds the source bounds.
pub(crate) fn crop_rgb_subrect(
    rgb: &[u8],
    src_w: u32,
    src_h: u32,
    x: u32,
    y: u32,
    dst_w: u32,
    dst_h: u32,
) -> Option<Vec<u8>> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return None;
    }
    let end_x = x.checked_add(dst_w)?;
    let end_y = y.checked_add(dst_h)?;
    if end_x > src_w || end_y > src_h {
        return None;
    }
    let expected = (src_w as usize).checked_mul(src_h as usize)?.checked_mul(3)?;
    if rgb.len() < expected {
        return None;
    }
    if x == 0 && y == 0 && dst_w == src_w && dst_h == src_h {
        return Some(rgb[..expected].to_vec());
    }
    let src_stride = (src_w as usize) * 3;
    let dst_stride = (dst_w as usize) * 3;
    let x_byte = (x as usize) * 3;
    let mut out = Vec::with_capacity(dst_stride * (dst_h as usize));
    for row in 0..(dst_h as usize) {
        let start = ((y as usize) + row) * src_stride + x_byte;
        out.extend_from_slice(&rgb[start..start + dst_stride]);
    }
    Some(out)
}

/// Resize raw RGB pixels if above `MAX_CAPTURE_EDGE`, encode as JPEG, and fall back to
/// `FALLBACK_CAPTURE_EDGE` once if the encoded JPEG exceeds `MAX_IMAGE_BYTES`.
pub(crate) fn encode_rgb_to_jpeg_capped(
    rgb: Vec<u8>,
    width: u32,
    height: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    let img = image::RgbImage::from_raw(width, height, rgb)
        .ok_or_else(|| "Screenshot buffer size did not match captured dimensions.".to_owned())?;
    let (target_w, target_h) = compute_scaled_size(width, height, MAX_CAPTURE_EDGE);
    let resized = if target_w != width || target_h != height {
        Some(image::imageops::resize(
            &img,
            target_w,
            target_h,
            image::imageops::FilterType::Triangle,
        ))
    } else {
        None
    };
    let active = resized.as_ref().unwrap_or(&img);
    let jpeg = encode_rgb_jpeg(active, JPEG_QUALITY)?;
    if jpeg.len() <= MAX_IMAGE_BYTES {
        return Ok((jpeg, active.width(), active.height()));
    }

    let (fb_w, fb_h) = compute_scaled_size(active.width(), active.height(), FALLBACK_CAPTURE_EDGE);
    let fb_img = if fb_w != active.width() || fb_h != active.height() {
        image::imageops::resize(active, fb_w, fb_h, image::imageops::FilterType::Triangle)
    } else {
        active.clone()
    };
    let fb_jpeg = encode_rgb_jpeg(&fb_img, 74)?;
    if fb_jpeg.len() > MAX_IMAGE_BYTES {
        return Err(format!(
            "Captured screenshot JPEG exceeded the {} KB limit ({} KB).",
            MAX_IMAGE_BYTES / 1024,
            fb_jpeg.len() / 1024
        ));
    }
    Ok((fb_jpeg, fb_img.width(), fb_img.height()))
}

/// Capture either `target_hwnd` (when `full_monitor == false` and a valid non-minimized window
/// handle is provided) or the monitor containing `target_hwnd` / primary monitor.
pub fn capture_screen(target_hwnd: Option<isize>, full_monitor: bool) -> Result<CapturedScreen, String> {
    #[cfg(windows)]
    {
        imp::capture_screen(target_hwnd, full_monitor)
    }
    #[cfg(not(windows))]
    {
        let _ = (target_hwnd, full_monitor);
        Err("Screen capture is only supported on Windows.".into())
    }
}

#[cfg(windows)]
mod imp {
    use super::{
        bgra_to_rgb, bitblt_rop_for_scope, checked_bgra_buffer_len, encode_rgb_to_jpeg_capped,
        is_mostly_black_rgb, resolve_capture_plan, CaptureRect, CapturedScreen,
    };
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO,
        MONITOR_DEFAULTTOPRIMARY, RGBQUAD,
    };
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetAncestor, GetLayeredWindowAttributes, GetSystemMetrics, GetWindow,
        GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
        IsWindowVisible, GA_ROOT, GWL_STYLE, GW_OWNER, LWA_ALPHA, SM_CXSCREEN, SM_CYSCREEN, WS_CAPTION,
    };

    const PW_RENDERFULLCONTENT: u32 = 2;

    struct ScreenDcGuard {
        hdc: HDC,
    }

    impl ScreenDcGuard {
        fn screen() -> Result<Self, String> {
            let hdc = unsafe { GetDC(std::ptr::null_mut()) };
            if hdc.is_null() {
                return Err("Windows could not acquire a screen device context.".into());
            }
            Ok(Self { hdc })
        }
    }

    impl Drop for ScreenDcGuard {
        fn drop(&mut self) {
            if !self.hdc.is_null() {
                unsafe {
                    ReleaseDC(std::ptr::null_mut(), self.hdc);
                }
            }
        }
    }

    struct MemDcGuard {
        hdc: HDC,
    }

    impl MemDcGuard {
        fn compatible(screen: HDC) -> Result<Self, String> {
            let hdc = unsafe { CreateCompatibleDC(screen) };
            if hdc.is_null() {
                return Err("Windows could not create a compatible memory DC for capture.".into());
            }
            Ok(Self { hdc })
        }
    }

    impl Drop for MemDcGuard {
        fn drop(&mut self) {
            if !self.hdc.is_null() {
                unsafe {
                    DeleteDC(self.hdc);
                }
            }
        }
    }

    struct BitmapGuard {
        hbmp: HBITMAP,
    }

    impl BitmapGuard {
        fn compatible(screen: HDC, width: i32, height: i32) -> Result<Self, String> {
            let hbmp = unsafe { CreateCompatibleBitmap(screen, width, height) };
            if hbmp.is_null() {
                return Err("Windows could not allocate a bitmap for screen capture.".into());
            }
            Ok(Self { hbmp })
        }
    }

    impl Drop for BitmapGuard {
        fn drop(&mut self) {
            if !self.hbmp.is_null() {
                unsafe {
                    DeleteObject(self.hbmp as HGDIOBJ);
                }
            }
        }
    }

    struct SelectedBitmapGuard {
        mem_dc: HDC,
        prev_obj: HGDIOBJ,
    }

    impl SelectedBitmapGuard {
        fn select(mem_dc: HDC, hbmp: HBITMAP) -> Result<Self, String> {
            let prev_obj = unsafe { SelectObject(mem_dc, hbmp as HGDIOBJ) };
            if prev_obj.is_null() {
                return Err("Windows could not select capture bitmap into memory DC.".into());
            }
            Ok(Self { mem_dc, prev_obj })
        }
    }

    impl Drop for SelectedBitmapGuard {
        fn drop(&mut self) {
            if !self.mem_dc.is_null() && !self.prev_obj.is_null() {
                unsafe {
                    SelectObject(self.mem_dc, self.prev_obj);
                }
            }
        }
    }

    fn read_dib_rgb(screen_dc: HDC, hbmp: HBITMAP, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // negative height for top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }; 1],
        };
        let bgra_len = checked_bgra_buffer_len(width, height)?;
        let mut bgra = vec![0u8; bgra_len];
        let copied = unsafe {
            GetDIBits(
                screen_dc,
                hbmp,
                0,
                height,
                bgra.as_mut_ptr() as *mut c_void,
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if copied == 0 {
            return Err("Windows could not read pixels from the captured bitmap.".into());
        }
        Ok(bgra_to_rgb(&bgra))
    }

    fn to_capture_rect(r: RECT) -> CaptureRect {
        CaptureRect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }

    fn outer_rect(hwnd: HWND) -> Option<RECT> {
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        (unsafe { GetWindowRect(hwnd, &mut rect) } != 0).then_some(rect)
    }

    fn frame_rect(hwnd: HWND) -> Option<RECT> {
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let hr = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut rect as *mut RECT) as *mut c_void,
                std::mem::size_of::<RECT>() as u32,
            )
        };
        (hr == 0).then_some(rect)
    }

    fn is_at_least(rect: &RECT, size: i32) -> bool {
        rect.right.saturating_sub(rect.left) >= size && rect.bottom.saturating_sub(rect.top) >= size
    }

    fn window_rects(hwnd: HWND) -> Option<(CaptureRect, CaptureRect)> {
        let frame = frame_rect(hwnd).filter(|r| is_at_least(r, 32)).map(to_capture_rect);
        let outer = outer_rect(hwnd).filter(|r| is_at_least(r, 32)).map(to_capture_rect);
        Some((frame.or(outer)?, outer.or(frame)?))
    }

    fn monitor_rect(hwnd: HWND) -> CaptureRect {
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
        if !hmon.is_null() {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT { left: 0, top: 0, right: 0, bottom: 0 },
                rcWork: RECT { left: 0, top: 0, right: 0, bottom: 0 },
                dwFlags: 0,
            };
            if unsafe { GetMonitorInfoW(hmon, &mut mi) } != 0 {
                let w = mi.rcMonitor.right.saturating_sub(mi.rcMonitor.left);
                let h = mi.rcMonitor.bottom.saturating_sub(mi.rcMonitor.top);
                if w > 0 && h > 0 {
                    return to_capture_rect(mi.rcMonitor);
                }
            }
        }
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1);
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1);
        CaptureRect { left: 0, top: 0, right: w, bottom: h }
    }

    /// Bounds of every other window that is drawn above `target`, or `None` once `target` is gone.
    /// Leaves out `own_pid` (Draftr's floating bar) and the target's own menus and dialogs.
    /// `EnumWindows` leaves out Windows' own pop-ups, such as notifications, Start and Search.
    pub(super) fn windows_front_to_back() -> Vec<HWND> {
        let next = |after: HWND| {
            let found =
                unsafe { FindWindowExW(std::ptr::null_mut(), after, std::ptr::null(), std::ptr::null()) };
            Some(found).filter(|hwnd| !hwnd.is_null())
        };
        std::iter::successors(next(std::ptr::null_mut()), |&hwnd| next(hwnd)).take(10_000).collect()
    }

    /// Unlike `window_rects`, keeps thin windows such as caption bars.
    pub(super) fn shown_bounds(hwnd: HWND) -> Option<CaptureRect> {
        let has_size = |r: &RECT| is_at_least(r, 1);
        frame_rect(hwnd)
            .filter(has_size)
            .or_else(|| outer_rect(hwnd).filter(has_size))
            .map(to_capture_rect)
    }

    pub(super) fn windows_above(target: HWND, own_pid: u32) -> Option<Vec<CaptureRect>> {
        fn window_pid(hwnd: HWND) -> u32 {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            pid
        }

        /// `GetAncestor(GA_ROOTOWNER)` misses owned windows that aren't popups, so follow owners here.
        fn is_owned_by(hwnd: HWND, owner: HWND) -> bool {
            std::iter::successors(Some(hwnd), |&h| {
                Some(unsafe { GetWindow(h, GW_OWNER) }).filter(|next| !next.is_null())
            })
            .take(16)
            .any(|h| h == owner)
        }

        fn is_drawn(hwnd: HWND) -> bool {
            if unsafe { IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 } {
                return false;
            }
            let mut cloaked = 0u32;
            let known = unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as u32,
                    (&mut cloaked as *mut u32) as *mut c_void,
                    std::mem::size_of::<u32>() as u32,
                )
            } == 0;
            if known && cloaked != 0 {
                return false;
            }
            let (mut alpha, mut flags) = (255u8, 0u32);
            let layered = unsafe {
                GetLayeredWindowAttributes(hwnd, std::ptr::null_mut(), &mut alpha, &mut flags)
            } != 0;
            !(layered && flags & LWA_ALPHA != 0 && alpha == 0)
        }

        let root = unsafe { GetAncestor(target, GA_ROOT) };
        let target = if root.is_null() { target } else { root };
        let target_pid = window_pid(target);
        // The list is cut short if a window closes while it's being read, so try again.
        let windows =
            (0..3).map(|_| windows_front_to_back()).find(|windows| windows.contains(&target))?;
        let above = windows.into_iter().take_while(|&hwnd| hwnd != target).filter(|&hwnd| {
            let pid = window_pid(hwnd);
            let has_title_bar =
                unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & WS_CAPTION == WS_CAPTION;
            let part_of_target = is_owned_by(hwnd, target) || (pid == target_pid && !has_title_bar);
            is_drawn(hwnd) && pid != own_pid && !part_of_target
        });
        Some(above.filter_map(shown_bounds).collect())
    }

    /// The backup copy reads the screen, not the window, so anything on top would be in the picture.
    fn check_only_target_shows(target: HWND, rect: CaptureRect) -> Result<(), String> {
        let still_there = unsafe { IsIconic(target) } == 0
            && window_rects(target).is_some_and(|(bounds, _)| bounds == rect);
        match windows_above(target, std::process::id()) {
            Some(above) if still_there => {
                if super::is_covered(rect, &above) {
                    Err(super::COVERED_WINDOW_ERROR.into())
                } else {
                    Ok(())
                }
            }
            _ => Err(super::MOVED_WINDOW_ERROR.into()),
        }
    }

    pub(super) fn capture_screen(
        target_hwnd: Option<isize>,
        full_monitor: bool,
    ) -> Result<CapturedScreen, String> {
        let hwnd: HWND = target_hwnd
            .filter(|&h| h != 0)
            .map(|h| h as HWND)
            .unwrap_or(std::ptr::null_mut());
        let valid_window = !full_monitor
            && !hwnd.is_null()
            && unsafe { IsWindow(hwnd) != 0 && IsIconic(hwnd) == 0 };

        let win_pair = if valid_window { window_rects(hwnd) } else { None };
        let mon = monitor_rect(hwnd);
        let plan = resolve_capture_plan(full_monitor, win_pair, mon)?;
        let rect = plan.rect;
        let pw_rect = plan.pw_rect;
        let scope_label = plan.scope_label.to_owned();
        let try_print_window = plan.try_print_window;

        let (width, height) = rect
            .dimensions()
            .ok_or_else(|| "Capture region was empty.".to_owned())?;

        let screen = ScreenDcGuard::screen()?;
        let mem = MemDcGuard::compatible(screen.hdc)?;
        let mut captured_rgb: Option<Vec<u8>> = None;

        if try_print_window {
            let (pw_w, pw_h) = pw_rect
                .dimensions()
                .ok_or_else(|| "Active window capture area was empty.".to_owned())?;
            super::checked_bgra_buffer_len(pw_w, pw_h)?;
            let pw_bmp = BitmapGuard::compatible(screen.hdc, pw_w as i32, pw_h as i32)?;
            let printed = {
                let _selected = SelectedBitmapGuard::select(mem.hdc, pw_bmp.hbmp)?;
                unsafe { PrintWindow(hwnd, mem.hdc, PW_RENDERFULLCONTENT) }
            };
            // `pw_bmp.hbmp` is deselected before calling `GetDIBits` (`read_dib_rgb`).
            if printed != 0 {
                if let Ok(full_rgb) = read_dib_rgb(screen.hdc, pw_bmp.hbmp, pw_w, pw_h) {
                    if !is_mostly_black_rgb(&full_rgb) {
                        if pw_w == width && pw_h == height {
                            captured_rgb = Some(full_rgb);
                        } else if rect.left >= pw_rect.left && rect.top >= pw_rect.top {
                            let dx = rect.left.saturating_sub(pw_rect.left) as u32;
                            let dy = rect.top.saturating_sub(pw_rect.top) as u32;
                            captured_rgb = super::crop_rgb_subrect(
                                &full_rgb, pw_w, pw_h, dx, dy, width, height,
                            );
                        }
                    }
                }
            }
        }

        let rgb = match captured_rgb {
            Some(rgb) => rgb,
            None => {
                super::checked_bgra_buffer_len(width, height)?;
                if try_print_window {
                    check_only_target_shows(hwnd, rect)?;
                }
                let bmp = BitmapGuard::compatible(screen.hdc, width as i32, height as i32)?;
                let rop = bitblt_rop_for_scope(try_print_window);
                let blt_ok = {
                    let _selected = SelectedBitmapGuard::select(mem.hdc, bmp.hbmp)?;
                    unsafe {
                        BitBlt(
                            mem.hdc,
                            0,
                            0,
                            width as i32,
                            height as i32,
                            screen.hdc,
                            rect.left,
                            rect.top,
                            rop,
                        )
                    }
                };
                if blt_ok == 0 {
                    return Err("Windows could not copy pixels from the screen.".into());
                }
                if try_print_window {
                    // Something may have opened or moved during the copy.
                    check_only_target_shows(hwnd, rect)?;
                }
                // `bmp.hbmp` is deselected before calling `GetDIBits` (`read_dib_rgb`).
                read_dib_rgb(screen.hdc, bmp.hbmp, width, height)?
            }
        };

        let (image_bytes, _out_w, _out_h) = encode_rgb_to_jpeg_capped(rgb, width, height)?;
        Ok(CapturedScreen {
            image_bytes,
            mime_type: "image/jpeg",
            scope_label,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> CaptureRect {
        CaptureRect { left, top, right, bottom }
    }

    #[test]
    fn covered_window_check_needs_a_real_overlap() {
        let target = rect(100, 100, 900, 700);
        assert!(!is_covered(target, &[]));
        assert!(is_covered(target, &[rect(0, 0, 1920, 1080)]), "fully covered");
        assert!(is_covered(target, &[rect(200, 200, 300, 300)]), "partly covered");
        assert!(is_covered(target, &[rect(0, 0, 50, 50), rect(850, 650, 1200, 900)]), "second one covers");
        // A thin strip can still show a line of private text.
        assert!(is_covered(target, &[rect(100, 100, 900, 120)]), "strip");
        assert!(!is_covered(target, &[rect(900, 100, 1500, 700)]), "side by side");
        assert!(!is_covered(target, &[rect(894, 100, 1500, 700)]), "snapped windows share a border");
        assert!(!is_covered(target, &[rect(100, 100, 128, 128)]), "tiny helper window");
        assert!(!is_covered(target, &[rect(500, 500, 400, 400)]), "empty bounds");
    }

    /// Real windows, far off-screen and never focused, so nothing appears in front of anyone.
    #[cfg(windows)]
    #[test]
    fn windows_above_finds_only_other_visible_windows_on_top() {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
            HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
            WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        struct TestWindow(HWND);
        impl TestWindow {
            fn new(style: u32, owner: HWND, left: i32) -> Self {
                let class: Vec<u16> = "Static\0".encode_utf16().collect();
                let hwnd = unsafe {
                    CreateWindowExW(
                        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                        class.as_ptr(),
                        class.as_ptr(),
                        style,
                        left,
                        -20_000,
                        400,
                        300,
                        owner,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    )
                };
                assert!(!hwnd.is_null());
                let window = Self(hwnd);
                window.alpha(255);
                unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
                window.to_top();
                window
            }
            fn alpha(&self, alpha: u8) {
                assert_ne!(unsafe { SetLayeredWindowAttributes(self.0, 0, alpha, LWA_ALPHA) }, 0);
            }
            fn to_top(&self) {
                let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
                assert_ne!(unsafe { SetWindowPos(self.0, HWND_TOPMOST, 0, 0, 0, 0, flags) }, 0);
            }
        }
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe { DestroyWindow(self.0) };
            }
        }

        let none = std::ptr::null_mut();
        // Only the test's own windows are this far off-screen.
        let above = |target: &TestWindow, own_pid: u32| -> usize {
            imp::windows_above(target.0, own_pid)
                .expect("target still open")
                .iter()
                .filter(|r| r.top <= -19_000)
                .count()
        };
        let below = TestWindow::new(WS_CAPTION, none, -20_000);
        let target = TestWindow::new(WS_CAPTION, none, -20_000);
        assert_eq!(above(&target, 0), 0, "a window underneath doesn't count");
        assert_eq!(above(&below, 0), 1, "the window on top does");

        let cover = TestWindow::new(WS_CAPTION, none, -19_800);
        assert_eq!(above(&target, 0), 1);
        assert_eq!(above(&target, std::process::id()), 0, "Draftr's own windows don't count");
        cover.alpha(0);
        assert_eq!(above(&target, 0), 0, "an invisible overlay doesn't count");
        cover.alpha(255);
        unsafe { ShowWindow(cover.0, SW_HIDE) };
        assert_eq!(above(&target, 0), 0, "a hidden window doesn't count");
        unsafe { ShowWindow(cover.0, SW_SHOWNOACTIVATE) };
        assert_eq!(above(&target, 0), 1);
        drop(cover);

        let _menu = TestWindow::new(WS_POPUP, none, -19_900);
        let _dialog = TestWindow::new(WS_CAPTION, target.0, -19_900);
        assert_eq!(above(&target, 0), 0, "the app's own menu and dialog belong in the picture");

        let gone = target.0;
        drop(_dialog);
        drop(target);
        assert!(imp::windows_above(gone, 0).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn window_list_includes_windows_own_popups_and_thin_strips() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, FindWindowW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        // Notifications, Start and Search use this window type. A PC without them has nothing to check.
        let class: Vec<u16> = "Windows.UI.Core.CoreWindow\0".encode_utf16().collect();
        let popup = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        if !popup.is_null() {
            assert!(imp::windows_front_to_back().contains(&popup), "a notification would be missed");
        }

        // Never shown, so nothing appears on screen.
        let class: Vec<u16> = "Static\0".encode_utf16().collect();
        let none = std::ptr::null_mut();
        let strip = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                -20_000,
                -20_000,
                800,
                24,
                none,
                none,
                none,
                std::ptr::null(),
            )
        };
        assert!(!strip.is_null());
        let bounds = imp::shown_bounds(strip);
        unsafe { DestroyWindow(strip) };
        // Windows may report screen pixels here, so compare the shape instead of the exact size.
        let (width, height) = bounds.and_then(CaptureRect::dimensions).expect("a caption bar was ignored");
        assert!(width >= 800 && width / height == 800 / 24, "{width}x{height}");
    }

    #[test]
    fn compute_scaled_size_preserves_aspect_ratio_and_bounds() {
        assert_eq!(compute_scaled_size(800, 600, 1024), (800, 600));
        assert_eq!(compute_scaled_size(1024, 768, 1024), (1024, 768));
        assert_eq!(compute_scaled_size(2560, 1440, 1024), (1024, 576));
        assert_eq!(compute_scaled_size(1080, 2160, 1024), (512, 1024));
        assert_eq!(compute_scaled_size(0, 0, 1024), (1, 1));
    }

    #[test]
    fn bgra_to_rgb_swaps_channels_cleanly() {
        let bgra = [10u8, 20, 30, 255, 1, 2, 3, 0];
        assert_eq!(bgra_to_rgb(&bgra), vec![30, 20, 10, 3, 2, 1]);
    }

    #[test]
    fn is_mostly_black_rgb_detects_blank_buffers() {
        assert!(is_mostly_black_rgb(&[]));
        assert!(is_mostly_black_rgb(&vec![0u8; 300 * 3]));
        let mut partial = vec![0u8; 300 * 3];
        partial[450] = 24;
        assert!(!is_mostly_black_rgb(&partial));
    }

    #[test]
    fn encode_rgb_to_jpeg_capped_downscales_and_outputs_valid_jpeg() {
        let w = 2560u32;
        let h = 1440u32;
        let mut rgb = vec![0u8; (w * h * 3) as usize];
        for (idx, chunk) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            chunk[0] = (idx % 251) as u8;
            chunk[1] = 64;
            chunk[2] = 128;
        }
        let (jpeg, out_w, out_h) = encode_rgb_to_jpeg_capped(rgb, w, h).expect("jpeg encoding");
        assert!(out_w <= MAX_CAPTURE_EDGE && out_h <= MAX_CAPTURE_EDGE);
        assert_eq!((out_w, out_h), (1024, 576));
        assert!(jpeg.starts_with(b"\xFF\xD8\xFF"));
        assert!(jpeg.len() <= MAX_IMAGE_BYTES);
    }

    #[test]
    fn crop_rgb_subrect_extracts_exact_region_and_guards_bounds() {
        // 4x3 RGB image where each pixel stores [x, y, 255]
        let mut src = Vec::with_capacity(4 * 3 * 3);
        for y in 0..3u8 {
            for x in 0..4u8 {
                src.extend_from_slice(&[x, y, 255]);
            }
        }
        let cropped = crop_rgb_subrect(&src, 4, 3, 1, 1, 2, 2).expect("valid crop");
        assert_eq!(cropped, vec![1, 1, 255, 2, 1, 255, 1, 2, 255, 2, 2, 255]);
        assert!(crop_rgb_subrect(&src, 4, 3, 3, 0, 2, 1).is_none());
        assert!(crop_rgb_subrect(&src, 4, 3, 0, 0, 0, 1).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn capture_screen_none_with_active_window_refuses_full_monitor_fallback() {
        let res = capture_screen(None, false);
        assert!(
            res.is_err(),
            "Active window capture with no target window must fail closed instead of silently capturing the full monitor: {res:?}"
        );
        let msg = res.unwrap_err();
        assert!(
            msg.contains("Full monitor"),
            "error should guide user to switch Capture scope to Full monitor, got: {msg}"
        );
    }

    #[test]
    fn resolve_capture_plan_refuses_full_monitor_fallback_when_active_window_requested() {
        let mon = CaptureRect { left: 0, top: 0, right: 1920, bottom: 1080 };
        let err = resolve_capture_plan(false, None, mon).unwrap_err();
        assert!(err.contains("No active window"), "got: {err}");
        assert!(err.contains("Full monitor"), "got: {err}");

        let full = resolve_capture_plan(true, None, mon).expect("full monitor allowed");
        assert_eq!(full.scope_label, "Full monitor");
        assert!(!full.try_print_window);
        assert_eq!(full.rect, mon);

        let ext = CaptureRect { left: 100, top: 100, right: 900, bottom: 700 };
        let frame = CaptureRect { left: 92, top: 100, right: 908, bottom: 708 };
        let active = resolve_capture_plan(false, Some((ext, frame)), mon).expect("active window");
        assert_eq!(active.scope_label, "Active window");
        assert!(active.try_print_window);
        assert_eq!(active.rect, ext);
        assert_eq!(active.pw_rect, frame);
    }

    #[test]
    fn bitblt_rop_excludes_captureblt_on_active_window_fallback() {
        assert_eq!(bitblt_rop_for_scope(true), SRCCOPY_ROP);
        assert_eq!(bitblt_rop_for_scope(true) & CAPTUREBLT_ROP, 0);
        assert_eq!(bitblt_rop_for_scope(false), SRCCOPY_ROP | CAPTUREBLT_ROP);
    }

    #[test]
    fn checked_bgra_len_and_rect_dimensions_reject_overflow_and_inverted_rects() {
        assert_eq!(
            CaptureRect { left: 200, top: 100, right: 100, bottom: 200 }.dimensions(),
            None
        );
        assert_eq!(
            CaptureRect { left: i32::MIN, top: 0, right: i32::MAX, bottom: 10 }.dimensions(),
            Some((i32::MAX as u32, 10))
        );
        assert_eq!(checked_bgra_buffer_len(1920, 1080).unwrap(), 1920 * 1080 * 4);
        assert!(checked_bgra_buffer_len(0, 100).is_err());
        assert!(checked_bgra_buffer_len(u32::MAX, 2).is_err());
        assert!(checked_bgra_buffer_len(20_000, 20_000).is_err());
    }
}
