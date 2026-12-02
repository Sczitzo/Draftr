//! Pure-Rust voice indicator animations for the floating Lantern card and Settings live preview.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

/// Selectable voice-indicator animation style for the floating Lantern card.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum LanternStyle {
    #[default]
    WordPlotter,
    LetterPlotter,
    CadPlotter,
    Lissajous,
    Chladni,
    Spirograph,
    Lorenz,
    Phyllotaxis,
    Fourier,
    ClassicRing,
}

impl LanternStyle {
    pub const ALL: [Self; 10] = [
        Self::WordPlotter,
        Self::LetterPlotter,
        Self::CadPlotter,
        Self::Lissajous,
        Self::Chladni,
        Self::Spirograph,
        Self::Lorenz,
        Self::Phyllotaxis,
        Self::Fourier,
        Self::ClassicRing,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::WordPlotter => "word_plotter",
            Self::LetterPlotter => "letter_plotter",
            Self::CadPlotter => "cad_plotter",
            Self::Lissajous => "lissajous",
            Self::Chladni => "chladni",
            Self::Spirograph => "spirograph",
            Self::Lorenz => "lorenz",
            Self::Phyllotaxis => "phyllotaxis",
            Self::Fourier => "fourier",
            Self::ClassicRing => "classic_ring",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        let norm = s.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|st| st.id() == norm || st.label().to_ascii_lowercase() == norm)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WordPlotter => "Word-to-Shape Plotter",
            Self::LetterPlotter => "Live Letter-Tracer Plotter",
            Self::CadPlotter => "Architectural CAD Plotter",
            Self::Lissajous => "Lissajous Harmonic Knot",
            Self::Chladni => "Chladni Acoustic Plate",
            Self::Spirograph => "Spirograph Epitrochoid",
            Self::Lorenz => "Lorenz Strange Attractor",
            Self::Phyllotaxis => "Phyllotaxis Golden Spiral",
            Self::Fourier => "Fourier Epicycle Builder",
            Self::ClassicRing => "Classic Voice Ring",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::WordPlotter => {
                "CoreXY plotter sketches blueprint icons for spoken keywords, holds ~2s, and slowly fades for the next word."
            }
            Self::LetterPlotter => {
                "CoreXY plotter traces the letters of each spoken word one crisp blueprint glyph at a time."
            }
            Self::CadPlotter => {
                "CoreXY plotter cycles through 5 CAD blueprints (cube, bridge, spiral, dome, Draftr) paced by your voice."
            }
            Self::Lissajous => {
                "Parametric oscilloscope harmonic knots shifting through 3:2, 4:3, and 5:4 ratios with a glowing beam."
            }
            Self::Chladni => {
                "144 cymatic grains migrate along real acoustic nodal equations as vocal modes shift."
            }
            Self::Spirograph => {
                "Rolling-gear hypotrochoid lace blooming outward with voice energy in dual ink layers."
            }
            Self::Lorenz => {
                "Numerical 3D Lorenz butterfly attractor whose chaotic velocity and wing orbit respond to speech."
            }
            Self::Phyllotaxis => {
                "108 Fibonacci golden-angle seeds pulsing with outward radial waves on vowels."
            }
            Self::Fourier => {
                "Five chained rotating vector circles sketching a living harmonic curve in real time."
            }
            Self::ClassicRing => {
                "Original 31 px wobbling circle and five vertical equalizer bars."
            }
        }
    }
}

/// Color tokens used to render a voice indicator inside either the dark Lantern card or Settings.
#[derive(Clone, Copy, Debug)]
pub struct VoicePalette {
    pub tile_bg: Color32,
    pub well_bg: Color32,
    pub grid: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub secondary: Color32,
    pub muted: Color32,
}

impl VoicePalette {
    /// Harmonized dark palette matching `src/lantern.rs`'s warm-charcoal floating card.
    pub fn for_lantern() -> Self {
        Self {
            tile_bg: Color32::from_rgb(32, 29, 26),
            well_bg: Color32::from_rgb(22, 20, 18),
            grid: Color32::from_rgba_unmultiplied(164, 147, 128, 34),
            border: Color32::from_rgb(164, 147, 128),
            accent: Color32::from_rgb(220, 192, 154),
            secondary: Color32::from_rgb(241, 233, 221),
            muted: Color32::from_rgb(200, 189, 175),
        }
    }

    /// Theme-adaptive palette for the Settings preview tile across all 18 light/dark themes.
    pub fn from_theme(p: &crate::theme::Palette) -> Self {
        let (tile_bg, well_bg) = if p.dark {
            (
                crate::theme::blend(p.bg, p.surface, 0.35),
                crate::theme::blend(p.nav, p.bg, 0.5),
            )
        } else {
            (
                crate::theme::blend(p.bg, p.surface2, 0.45),
                crate::theme::blend(p.surface2, p.bg, 0.35),
            )
        };
        let grid_alpha = if p.dark { 28 } else { 32 };
        Self {
            tile_bg,
            well_bg,
            grid: Color32::from_rgba_unmultiplied(p.line.r(), p.line.g(), p.line.b(), grid_alpha),
            border: p.line,
            accent: p.accent,
            secondary: p.fg,
            muted: p.muted,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShapeId {
    Draftr,
    Rocket,
    Coffee,
    House,
    Star,
    Gear,
    Bug,
    Mail,
    Clock,
    Heart,
    Cloud,
    Bolt,
    Note,
    Check,
    Music,
    Code,
    Key,
    Sun,
    Chat,
}

impl ShapeId {
    fn label(self) -> &'static str {
        match self {
            Self::Draftr => "DRAFTR",
            Self::Rocket => "ROCKET",
            Self::Coffee => "COFFEE",
            Self::House => "HOUSE",
            Self::Star => "STAR",
            Self::Gear => "GEAR",
            Self::Bug => "BUG",
            Self::Mail => "MAIL",
            Self::Clock => "CLOCK",
            Self::Heart => "HEART",
            Self::Cloud => "CLOUD",
            Self::Bolt => "BOLT",
            Self::Note => "DRAFT",
            Self::Check => "SHIP",
            Self::Music => "AUDIO",
            Self::Code => "CODE",
            Self::Key => "KEY",
            Self::Sun => "SUN",
            Self::Chat => "CHAT",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        match word {
            "draftr" => Some(Self::Draftr),
            "rocket" | "launch" | "space" | "shipped" => Some(Self::Rocket),
            "coffee" | "cup" | "tea" | "espresso" | "mug" => Some(Self::Coffee),
            "house" | "home" | "room" | "building" => Some(Self::House),
            "star" | "light" | "favorite" => Some(Self::Star),
            "gear" | "settings" | "config" | "engine" => Some(Self::Gear),
            "bug" | "fix" | "debug" | "error" => Some(Self::Bug),
            "mail" | "email" | "send" | "message" | "inbox" => Some(Self::Mail),
            "clock" | "time" | "schedule" | "timer" | "alarm" => Some(Self::Clock),
            "heart" | "love" | "like" => Some(Self::Heart),
            "cloud" | "save" | "sync" | "upload" => Some(Self::Cloud),
            "bolt" | "fast" | "speed" | "quick" | "flash" => Some(Self::Bolt),
            "draft" | "plan" | "note" | "notes" | "blueprint" | "write" => Some(Self::Note),
            "check" | "ship" | "done" | "verify" | "pass" => Some(Self::Check),
            "music" | "sound" | "voice" | "audio" | "mic" | "listen" => Some(Self::Music),
            "code" | "rust" | "app" | "build" | "function" => Some(Self::Code),
            "key" | "lock" | "secret" | "token" => Some(Self::Key),
            "sun" | "day" | "morning" | "bright" => Some(Self::Sun),
            "chat" | "talk" | "speak" | "say" | "hello" => Some(Self::Chat),
            _ => None,
        }
    }

    fn strokes(self) -> &'static [&'static [[f32; 2]]] {
        match self {
            Self::Draftr => &[
                &[[0.20, 0.16], [0.52, 0.16], [0.76, 0.28], [0.84, 0.50], [0.76, 0.72], [0.52, 0.84], [0.20, 0.84]],
                &[[0.26, 0.38], [0.26, 0.62]],
                &[[0.44, 0.28], [0.44, 0.72]],
                &[[0.62, 0.38], [0.62, 0.62]],
            ],
            Self::Rocket => &[
                &[[0.50, 0.06], [0.68, 0.28], [0.68, 0.72], [0.32, 0.72], [0.32, 0.28], [0.50, 0.06]],
                &[[0.32, 0.56], [0.16, 0.78], [0.32, 0.72]],
                &[[0.68, 0.56], [0.84, 0.78], [0.68, 0.72]],
                &[[0.50, 0.32], [0.58, 0.40], [0.50, 0.48], [0.42, 0.40], [0.50, 0.32]],
                &[[0.38, 0.74], [0.50, 0.95], [0.62, 0.74]],
            ],
            Self::Coffee => &[
                &[[0.20, 0.38], [0.20, 0.86], [0.68, 0.86], [0.68, 0.38], [0.20, 0.38]],
                &[[0.68, 0.46], [0.84, 0.46], [0.86, 0.68], [0.68, 0.72]],
                &[[0.34, 0.28], [0.30, 0.18], [0.38, 0.08]],
                &[[0.52, 0.28], [0.48, 0.18], [0.56, 0.08]],
            ],
            Self::House => &[
                &[[0.12, 0.46], [0.50, 0.14], [0.88, 0.46]],
                &[[0.22, 0.42], [0.22, 0.88], [0.78, 0.88], [0.78, 0.42]],
                &[[0.42, 0.88], [0.42, 0.60], [0.58, 0.60], [0.58, 0.88]],
                &[[0.66, 0.28], [0.66, 0.14], [0.76, 0.14], [0.76, 0.36]],
            ],
            Self::Star => &[&[
                [0.50, 0.08], [0.62, 0.36], [0.92, 0.38], [0.68, 0.58], [0.76, 0.88],
                [0.50, 0.72], [0.24, 0.88], [0.32, 0.58], [0.08, 0.38], [0.38, 0.36], [0.50, 0.08],
            ]],
            Self::Gear => &[
                &[
                    [0.44, 0.08], [0.56, 0.08], [0.60, 0.20], [0.72, 0.24], [0.82, 0.16],
                    [0.90, 0.26], [0.82, 0.36], [0.84, 0.44], [0.94, 0.48], [0.94, 0.58],
                    [0.82, 0.62], [0.78, 0.72], [0.86, 0.82], [0.76, 0.90], [0.66, 0.82],
                    [0.56, 0.84], [0.54, 0.94], [0.44, 0.94], [0.40, 0.82], [0.28, 0.78],
                    [0.18, 0.86], [0.10, 0.76], [0.18, 0.66], [0.16, 0.56], [0.06, 0.52],
                    [0.06, 0.42], [0.18, 0.38], [0.22, 0.28], [0.14, 0.18], [0.24, 0.10],
                    [0.34, 0.18], [0.44, 0.16], [0.44, 0.08],
                ],
                &[[0.50, 0.34], [0.64, 0.40], [0.64, 0.60], [0.50, 0.66], [0.36, 0.60], [0.36, 0.40], [0.50, 0.34]],
            ],
            Self::Bug => &[
                &[[0.50, 0.26], [0.68, 0.38], [0.70, 0.72], [0.50, 0.86], [0.30, 0.72], [0.32, 0.38], [0.50, 0.26]],
                &[[0.38, 0.32], [0.50, 0.16], [0.62, 0.32]],
                &[[0.42, 0.18], [0.32, 0.08]],
                &[[0.58, 0.18], [0.68, 0.08]],
                &[[0.31, 0.46], [0.14, 0.40]],
                &[[0.30, 0.60], [0.12, 0.62]],
                &[[0.32, 0.74], [0.18, 0.86]],
                &[[0.69, 0.46], [0.86, 0.40]],
                &[[0.70, 0.60], [0.88, 0.62]],
                &[[0.68, 0.74], [0.82, 0.86]],
            ],
            Self::Mail => &[
                &[[0.12, 0.24], [0.88, 0.24], [0.88, 0.78], [0.12, 0.78], [0.12, 0.24]],
                &[[0.12, 0.26], [0.50, 0.56], [0.88, 0.26]],
            ],
            Self::Clock => &[
                &[
                    [0.50, 0.12], [0.76, 0.22], [0.88, 0.50], [0.76, 0.78],
                    [0.50, 0.88], [0.24, 0.78], [0.12, 0.50], [0.24, 0.22], [0.50, 0.12],
                ],
                &[[0.50, 0.26], [0.50, 0.52], [0.70, 0.62]],
            ],
            Self::Heart => &[&[
                [0.50, 0.86], [0.14, 0.52], [0.12, 0.30], [0.28, 0.16], [0.44, 0.20],
                [0.50, 0.32], [0.56, 0.20], [0.72, 0.16], [0.88, 0.30], [0.86, 0.52], [0.50, 0.86],
            ]],
            Self::Cloud => &[&[
                [0.22, 0.72], [0.78, 0.72], [0.90, 0.60], [0.84, 0.44], [0.68, 0.40],
                [0.56, 0.26], [0.36, 0.30], [0.26, 0.44], [0.12, 0.52], [0.14, 0.66], [0.22, 0.72],
            ]],
            Self::Bolt => &[&[[0.58, 0.08], [0.22, 0.52], [0.48, 0.52], [0.38, 0.92], [0.78, 0.44], [0.52, 0.44], [0.58, 0.08]]],
            Self::Note => &[
                &[[0.22, 0.12], [0.68, 0.12], [0.80, 0.24], [0.80, 0.88], [0.22, 0.88], [0.22, 0.12]],
                &[[0.34, 0.40], [0.66, 0.40]],
                &[[0.34, 0.56], [0.66, 0.56]],
                &[[0.34, 0.72], [0.54, 0.72]],
            ],
            Self::Check => &[
                &[
                    [0.50, 0.12], [0.78, 0.24], [0.88, 0.50], [0.78, 0.76],
                    [0.50, 0.88], [0.22, 0.76], [0.12, 0.50], [0.22, 0.24], [0.50, 0.12],
                ],
                &[[0.30, 0.52], [0.44, 0.66], [0.72, 0.36]],
            ],
            Self::Music => &[
                &[[0.20, 0.52], [0.20, 0.64]],
                &[[0.35, 0.34], [0.35, 0.74]],
                &[[0.50, 0.18], [0.50, 0.86]],
                &[[0.65, 0.32], [0.65, 0.72]],
                &[[0.80, 0.44], [0.80, 0.64]],
            ],
            Self::Code => &[
                &[[0.36, 0.24], [0.14, 0.50], [0.36, 0.76]],
                &[[0.64, 0.24], [0.86, 0.50], [0.64, 0.76]],
                &[[0.56, 0.20], [0.44, 0.80]],
            ],
            Self::Key => &[
                &[[0.30, 0.28], [0.46, 0.36], [0.46, 0.58], [0.30, 0.66], [0.14, 0.58], [0.14, 0.36], [0.30, 0.28]],
                &[[0.46, 0.47], [0.88, 0.47], [0.88, 0.64]],
                &[[0.70, 0.47], [0.70, 0.60]],
            ],
            Self::Sun => &[
                &[[0.50, 0.30], [0.66, 0.38], [0.70, 0.50], [0.66, 0.62], [0.50, 0.70], [0.34, 0.62], [0.30, 0.50], [0.34, 0.38], [0.50, 0.30]],
                &[[0.50, 0.10], [0.50, 0.20]],
                &[[0.50, 0.80], [0.50, 0.90]],
                &[[0.10, 0.50], [0.20, 0.50]],
                &[[0.80, 0.50], [0.90, 0.50]],
                &[[0.22, 0.22], [0.29, 0.29]],
                &[[0.78, 0.22], [0.71, 0.29]],
                &[[0.22, 0.78], [0.29, 0.71]],
                &[[0.78, 0.78], [0.71, 0.71]],
            ],
            Self::Chat => &[
                &[[0.14, 0.20], [0.86, 0.20], [0.86, 0.66], [0.44, 0.66], [0.24, 0.84], [0.28, 0.66], [0.14, 0.66], [0.14, 0.20]],
                &[[0.30, 0.43], [0.70, 0.43]],
            ],
        }
    }
}

fn cad_blueprint(idx: usize) -> (&'static str, &'static [&'static [[f32; 2]]]) {
    match idx % 5 {
        0 => (
            "ISO CUBE",
            &[
                &[[0.50, 0.12], [0.84, 0.31], [0.84, 0.69], [0.50, 0.88], [0.16, 0.69], [0.16, 0.31], [0.50, 0.12]],
                &[[0.16, 0.31], [0.50, 0.50], [0.84, 0.31]],
                &[[0.50, 0.50], [0.50, 0.88]],
                &[[0.50, 0.12], [0.50, 0.50]],
            ],
        ),
        1 => (
            "BRIDGE",
            &[
                &[[0.08, 0.66], [0.92, 0.66]],
                &[[0.28, 0.80], [0.28, 0.24]],
                &[[0.72, 0.80], [0.72, 0.24]],
                &[[0.08, 0.66], [0.28, 0.24], [0.40, 0.48], [0.50, 0.56], [0.60, 0.48], [0.72, 0.24], [0.92, 0.66]],
                &[[0.40, 0.48], [0.40, 0.66]],
                &[[0.50, 0.56], [0.50, 0.66]],
                &[[0.60, 0.48], [0.60, 0.66]],
            ],
        ),
        2 => (
            "GOLDEN",
            &[
                &[[0.14, 0.20], [0.86, 0.20], [0.86, 0.80], [0.14, 0.80], [0.14, 0.20]],
                &[[0.58, 0.20], [0.58, 0.80]],
                &[[0.58, 0.56], [0.86, 0.56]],
                &[[0.68, 0.56], [0.68, 0.80]],
                &[[0.14, 0.80], [0.18, 0.50], [0.34, 0.28], [0.58, 0.20], [0.78, 0.30], [0.86, 0.56], [0.76, 0.74], [0.58, 0.68]],
            ],
        ),
        3 => (
            "DOME",
            &[
                &[[0.12, 0.76], [0.88, 0.76]],
                &[[0.12, 0.76], [0.18, 0.46], [0.34, 0.26], [0.50, 0.18], [0.66, 0.26], [0.82, 0.46], [0.88, 0.76]],
                &[[0.18, 0.46], [0.82, 0.46]],
                &[[0.12, 0.76], [0.34, 0.46], [0.50, 0.18], [0.66, 0.46], [0.88, 0.76]],
                &[[0.34, 0.46], [0.50, 0.76], [0.66, 0.46]],
            ],
        ),
        _ => ("DRAFTR", ShapeId::Draftr.strokes()),
    }
}

fn glyph_strokes(ch: char) -> &'static [&'static [[f32; 2]]] {
    match ch.to_ascii_uppercase() {
        'A' => &[&[[0.1, 1.0], [0.5, 0.0], [0.9, 1.0]], &[[0.25, 0.65], [0.75, 0.65]]],
        'B' => &[
            &[[0.15, 1.0], [0.15, 0.0], [0.65, 0.0], [0.85, 0.15], [0.85, 0.35], [0.65, 0.48], [0.15, 0.48]],
            &[[0.65, 0.48], [0.88, 0.62], [0.88, 0.85], [0.65, 1.0], [0.15, 1.0]],
        ],
        'C' => &[&[[0.88, 0.2], [0.65, 0.0], [0.3, 0.0], [0.12, 0.22], [0.12, 0.78], [0.3, 1.0], [0.65, 1.0], [0.88, 0.8]]],
        'D' => &[&[[0.15, 0.0], [0.15, 1.0], [0.6, 1.0], [0.88, 0.75], [0.88, 0.25], [0.6, 0.0], [0.15, 0.0]]],
        'E' => &[&[[0.85, 0.0], [0.15, 0.0], [0.15, 1.0], [0.85, 1.0]], &[[0.15, 0.5], [0.68, 0.5]]],
        'F' => &[&[[0.85, 0.0], [0.15, 0.0], [0.15, 1.0]], &[[0.15, 0.5], [0.68, 0.5]]],
        'G' => &[&[[0.86, 0.2], [0.65, 0.0], [0.3, 0.0], [0.12, 0.22], [0.12, 0.78], [0.3, 1.0], [0.72, 1.0], [0.88, 0.78], [0.88, 0.52], [0.54, 0.52]]],
        'H' => &[&[[0.15, 0.0], [0.15, 1.0]], &[[0.85, 0.0], [0.85, 1.0]], &[[0.15, 0.5], [0.85, 0.5]]],
        'I' => &[&[[0.28, 0.0], [0.72, 0.0]], &[[0.5, 0.0], [0.5, 1.0]], &[[0.28, 1.0], [0.72, 1.0]]],
        'J' => &[&[[0.3, 0.0], [0.8, 0.0], [0.8, 0.78], [0.6, 1.0], [0.32, 1.0], [0.16, 0.78]]],
        'K' => &[&[[0.16, 0.0], [0.16, 1.0]], &[[0.85, 0.0], [0.16, 0.55], [0.85, 1.0]]],
        'L' => &[&[[0.18, 0.0], [0.18, 1.0], [0.85, 1.0]]],
        'M' => &[&[[0.1, 1.0], [0.1, 0.0], [0.5, 0.58], [0.9, 0.0], [0.9, 1.0]]],
        'N' => &[&[[0.14, 1.0], [0.14, 0.0], [0.86, 1.0], [0.86, 0.0]]],
        'O' => &[&[[0.5, 0.0], [0.85, 0.22], [0.85, 0.78], [0.5, 1.0], [0.15, 0.78], [0.15, 0.22], [0.5, 0.0]]],
        'P' => &[&[[0.18, 1.0], [0.18, 0.0], [0.7, 0.0], [0.88, 0.18], [0.88, 0.38], [0.7, 0.54], [0.18, 0.54]]],
        'Q' => &[&[[0.5, 0.0], [0.85, 0.22], [0.85, 0.78], [0.5, 1.0], [0.15, 0.78], [0.15, 0.22], [0.5, 0.0]], &[[0.56, 0.68], [0.90, 1.0]]],
        'R' => &[&[[0.18, 1.0], [0.18, 0.0], [0.68, 0.0], [0.86, 0.18], [0.86, 0.38], [0.68, 0.52], [0.18, 0.52]], &[[0.54, 0.52], [0.88, 1.0]]],
        'S' => &[&[[0.84, 0.16], [0.64, 0.0], [0.3, 0.0], [0.14, 0.18], [0.18, 0.4], [0.82, 0.6], [0.86, 0.82], [0.68, 1.0], [0.32, 1.0], [0.12, 0.84]]],
        'T' => &[&[[0.1, 0.0], [0.9, 0.0]], &[[0.5, 0.0], [0.5, 1.0]]],
        'U' => &[&[[0.16, 0.0], [0.16, 0.76], [0.36, 1.0], [0.64, 1.0], [0.84, 0.76], [0.84, 0.0]]],
        'V' => &[&[[0.12, 0.0], [0.5, 1.0], [0.88, 0.0]]],
        'W' => &[&[[0.08, 0.0], [0.28, 1.0], [0.5, 0.42], [0.72, 1.0], [0.92, 0.0]]],
        'X' => &[&[[0.14, 0.0], [0.86, 1.0]], &[[0.86, 0.0], [0.14, 1.0]]],
        'Y' => &[&[[0.14, 0.0], [0.5, 0.5], [0.86, 0.0]], &[[0.5, 0.5], [0.5, 1.0]]],
        'Z' => &[&[[0.14, 0.0], [0.86, 0.0], [0.14, 1.0], [0.86, 1.0]]],
        '0' => &[&[[0.5, 0.0], [0.82, 0.2], [0.82, 0.8], [0.5, 1.0], [0.18, 0.8], [0.18, 0.2], [0.5, 0.0]], &[[0.22, 0.78], [0.78, 0.22]]],
        '1' => &[&[[0.32, 0.2], [0.52, 0.0], [0.52, 1.0]], &[[0.28, 1.0], [0.76, 1.0]]],
        '2' => &[&[[0.18, 0.22], [0.36, 0.0], [0.68, 0.0], [0.84, 0.2], [0.8, 0.44], [0.16, 1.0], [0.86, 1.0]]],
        '3' => &[&[[0.18, 0.16], [0.38, 0.0], [0.68, 0.0], [0.84, 0.2], [0.66, 0.48], [0.42, 0.48]], &[[0.66, 0.48], [0.86, 0.72], [0.68, 1.0], [0.36, 1.0], [0.16, 0.84]]],
        '4' => &[&[[0.7, 1.0], [0.7, 0.0], [0.14, 0.68], [0.88, 0.68]]],
        '5' => &[&[[0.82, 0.0], [0.22, 0.0], [0.18, 0.44], [0.64, 0.44], [0.86, 0.64], [0.84, 0.86], [0.62, 1.0], [0.24, 1.0], [0.16, 0.84]]],
        '6' => &[&[[0.78, 0.12], [0.56, 0.0], [0.3, 0.12], [0.16, 0.44], [0.16, 0.8], [0.38, 1.0], [0.7, 1.0], [0.86, 0.78], [0.74, 0.52], [0.32, 0.52], [0.16, 0.66]]],
        '7' => &[&[[0.16, 0.0], [0.86, 0.0], [0.42, 1.0]]],
        '8' => &[&[[0.5, 0.48], [0.22, 0.34], [0.22, 0.14], [0.5, 0.0], [0.78, 0.14], [0.78, 0.34], [0.5, 0.48], [0.18, 0.66], [0.18, 0.86], [0.5, 1.0], [0.82, 0.86], [0.82, 0.66], [0.5, 0.48]]],
        '9' => &[&[[0.84, 0.34], [0.68, 0.52], [0.3, 0.52], [0.16, 0.3], [0.28, 0.0], [0.68, 0.0], [0.84, 0.2], [0.84, 0.64], [0.62, 1.0], [0.26, 0.92]]],
        _ => &[],
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum PlotPhase {
    Idle,
    Drawing,
    Holding { elapsed: f32, duration: f32 },
    Fading { elapsed: f32, duration: f32 },
}

#[derive(Clone, Debug)]
struct PlotJob {
    phase: PlotPhase,
    strokes: &'static [&'static [[f32; 2]]],
    label: String,
    stroke_idx: usize,
    seg_idx: usize,
    seg_t: f32,
    hopping: bool,
    hop_t: f32,
    hop_from: [f32; 2],
    hop_to: [f32; 2],
    pen_norm: [f32; 2],
    completed: Vec<[f32; 4]>,
    flashes: Vec<([f32; 2], f32)>,
}

impl Default for PlotJob {
    fn default() -> Self {
        Self {
            phase: PlotPhase::Idle,
            strokes: &[],
            label: String::new(),
            stroke_idx: 0,
            seg_idx: 0,
            seg_t: 0.0,
            hopping: false,
            hop_t: 0.0,
            hop_from: [0.5, 0.5],
            hop_to: [0.5, 0.5],
            pen_norm: [0.5, 0.5],
            completed: Vec::new(),
            flashes: Vec::new(),
        }
    }
}

impl PlotJob {
    fn start(&mut self, strokes: &'static [&'static [[f32; 2]]], label: impl Into<String>) {
        let start_pt = strokes.first().and_then(|s| s.first()).copied().unwrap_or([0.5, 0.5]);
        self.strokes = strokes;
        self.label = label.into();
        self.stroke_idx = 0;
        self.seg_idx = 0;
        self.seg_t = 0.0;
        self.completed.clear();
        self.flashes.clear();
        if strokes.is_empty() {
            self.phase = PlotPhase::Idle;
            self.hopping = false;
            return;
        }
        self.phase = PlotPhase::Drawing;
        let dist = (self.pen_norm[0] - start_pt[0]).hypot(self.pen_norm[1] - start_pt[1]);
        if dist > 0.04 {
            self.hopping = true;
            self.hop_t = 0.0;
            self.hop_from = self.pen_norm;
            self.hop_to = start_pt;
        } else {
            self.hopping = false;
            self.pen_norm = start_pt;
        }
    }

    fn alpha(&self) -> f32 {
        match self.phase {
            PlotPhase::Idle => 0.0,
            PlotPhase::Drawing | PlotPhase::Holding { .. } => 1.0,
            PlotPhase::Fading { elapsed, duration } => {
                let u = (elapsed / duration.max(1e-3)).clamp(0.0, 1.0);
                // Smoothstep fade 1 -> 0
                1.0 - (u * u * (3.0 - 2.0 * u))
            }
        }
    }

    fn advance_to_next_stroke(&mut self, from: [f32; 2], hold_secs: f32) -> bool {
        while self.stroke_idx < self.strokes.len() && self.strokes[self.stroke_idx].is_empty() {
            self.stroke_idx += 1;
        }
        if self.stroke_idx >= self.strokes.len() {
            self.phase = PlotPhase::Holding {
                elapsed: 0.0,
                duration: hold_secs,
            };
            return false;
        }
        let next_pt = self.strokes[self.stroke_idx][0];
        if (next_pt[0] - from[0]).hypot(next_pt[1] - from[1]) > 0.03 {
            self.hopping = true;
            self.hop_t = 0.0;
            self.hop_from = from;
            self.hop_to = next_pt;
            true
        } else {
            self.pen_norm = next_pt;
            false
        }
    }

    fn step(&mut self, dt: f32, energy: f32, hold_secs: f32, fade_secs: f32) -> bool {
        for i in (0..self.flashes.len()).rev() {
            self.flashes[i].1 += dt;
            if self.flashes[i].1 > 0.35 {
                self.flashes.swap_remove(i);
            }
        }

        match self.phase {
            PlotPhase::Idle => false,
            PlotPhase::Drawing => {
                if self.hopping {
                    self.hop_t += dt * 18.0;
                    let k = self.hop_t.clamp(0.0, 1.0);
                    self.pen_norm = [
                        self.hop_from[0] + (self.hop_to[0] - self.hop_from[0]) * k,
                        self.hop_from[1] + (self.hop_to[1] - self.hop_from[1]) * k,
                    ];
                    if k >= 1.0 {
                        self.hopping = false;
                        self.hop_t = 0.0;
                    }
                    return false;
                }

                // Brisk completion (~0.35-0.50s) even if voice dips briefly mid-shape.
                let speed = 5.2 * (1.0 + energy.max(0.65) * 1.1);
                let mut budget = dt * speed;
                while budget > 0.0 && self.stroke_idx < self.strokes.len() {
                    let poly = self.strokes[self.stroke_idx];
                    if self.seg_idx + 1 >= poly.len() {
                        self.stroke_idx += 1;
                        self.seg_idx = 0;
                        self.seg_t = 0.0;
                        let entered_hop = self.advance_to_next_stroke(self.pen_norm, hold_secs);
                        if entered_hop || self.phase != PlotPhase::Drawing {
                            break;
                        }
                        continue;
                    }

                    let a = poly[self.seg_idx];
                    let b = poly[self.seg_idx + 1];
                    let seg_len = (b[0] - a[0]).hypot(b[1] - a[1]).max(0.05);
                    let rem = (1.0 - self.seg_t) * seg_len;
                    if budget >= rem {
                        budget -= rem;
                        self.completed.push([a[0], a[1], b[0], b[1]]);
                        self.flashes.push((b, 0.0));
                        self.pen_norm = b;
                        self.seg_idx += 1;
                        self.seg_t = 0.0;
                        if self.seg_idx + 1 >= poly.len() {
                            self.stroke_idx += 1;
                            self.seg_idx = 0;
                            let entered_hop = self.advance_to_next_stroke(b, hold_secs);
                            if entered_hop || self.phase != PlotPhase::Drawing {
                                break;
                            }
                        }
                    } else {
                        self.seg_t += budget / seg_len;
                        budget = 0.0;
                        self.pen_norm = [
                            a[0] + (b[0] - a[0]) * self.seg_t,
                            a[1] + (b[1] - a[1]) * self.seg_t,
                        ];
                    }
                }
                false
            }
            PlotPhase::Holding { elapsed, duration } => {
                let next = elapsed + dt;
                if next >= duration {
                    self.phase = PlotPhase::Fading {
                        elapsed: 0.0,
                        duration: fade_secs,
                    };
                } else {
                    self.phase = PlotPhase::Holding {
                        elapsed: next,
                        duration,
                    };
                }
                false
            }
            PlotPhase::Fading { elapsed, duration } => {
                let next = elapsed + dt;
                if next >= duration {
                    self.phase = PlotPhase::Idle;
                    self.completed.clear();
                    self.strokes = &[];
                    true
                } else {
                    self.phase = PlotPhase::Fading {
                        elapsed: next,
                        duration,
                    };
                    false
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
struct ChladniGrain {
    x: f32,
    y: f32,
    home_x: f32,
    home_y: f32,
}

/// Persistent animation state shared across Lantern frames or Settings preview.
#[derive(Clone, Debug)]
pub struct VoiceAnimState {
    prev_energy: f32,
    onset: f32,
    time_accum: f32,

    // Word / Letter / CAD plotter tracking
    prev_tokens: Vec<String>,
    word_job: PlotJob,
    current_shape: Option<ShapeId>,
    pending_shape: Option<ShapeId>,

    letter_job: PlotJob,
    letter_queue: VecDeque<(char, String)>,

    cad_job: PlotJob,
    cad_idx: usize,

    // Math/Science states
    lissa_phase: f32,
    lissa_mode_idx: usize,
    lissa_blend: f32,

    chladni_mode_idx: usize,
    chladni_grains: Vec<ChladniGrain>,

    spiro_d: f32,
    spiro_d_vel: f32,
    spiro_spin: f32,

    lorenz_x: f32,
    lorenz_y: f32,
    lorenz_z: f32,
    lorenz_spin: f32,
    lorenz_trail: VecDeque<[f32; 3]>,

    phyllo_pulse: f32,
    phyllo_vel: f32,
    phyllo_wave_phase: f32,

    fourier_phase: f32,
    fourier_trail: VecDeque<[f32; 2]>,
}

impl Default for VoiceAnimState {
    fn default() -> Self {
        let mut grains = Vec::with_capacity(144);
        for i in 0..144 {
            let a = i as f32 * 2.3999632;
            let r = ((i as f32 + 0.5) / 144.0).sqrt() * 0.88;
            let x = a.cos() * r;
            let y = a.sin() * r;
            grains.push(ChladniGrain {
                x,
                y,
                home_x: x,
                home_y: y,
            });
        }
        Self {
            prev_energy: 0.0,
            onset: 0.0,
            time_accum: 0.0,
            prev_tokens: Vec::new(),
            word_job: PlotJob::default(),
            current_shape: None,
            pending_shape: None,
            letter_job: PlotJob::default(),
            letter_queue: VecDeque::new(),
            cad_job: PlotJob::default(),
            cad_idx: 0,
            lissa_phase: 0.0,
            lissa_mode_idx: 0,
            lissa_blend: 0.0,
            chladni_mode_idx: 0,
            chladni_grains: grains,
            spiro_d: 6.5,
            spiro_d_vel: 0.0,
            spiro_spin: 0.0,
            lorenz_x: 0.1,
            lorenz_y: 0.0,
            lorenz_z: 20.0,
            lorenz_spin: 0.0,
            lorenz_trail: VecDeque::with_capacity(160),
            phyllo_pulse: 0.0,
            phyllo_vel: 0.0,
            phyllo_wave_phase: 0.0,
            fourier_phase: 0.0,
            fourier_trail: VecDeque::with_capacity(120),
        }
    }
}

impl VoiceAnimState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Advance the active animation by `dt` seconds.
    pub fn step(&mut self, style: LanternStyle, card_text: &str, energy: f32, dt: f32, animated: bool) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.05) } else { 0.0 };
        let energy = if energy.is_finite() { energy.clamp(0.0, 1.0) } else { 0.0 };
        self.time_accum += dt;

        let delta = energy - self.prev_energy;
        let is_onset = if delta > 0.032 && self.onset < 0.25 {
            self.onset = (delta * 14.0).min(1.0);
            true
        } else {
            self.onset = (self.onset - dt * 3.2).max(0.0);
            false
        };
        self.prev_energy = energy;

        if !animated {
            return;
        }

        match style {
            LanternStyle::WordPlotter => self.step_word_plotter(card_text, energy, dt),
            LanternStyle::LetterPlotter => self.step_letter_plotter(card_text, energy, dt),
            LanternStyle::CadPlotter => self.step_cad_plotter(energy, dt),
            LanternStyle::Lissajous => {
                if energy > 0.04 {
                    self.lissa_phase += dt * (1.2 + energy * 3.0);
                    self.lissa_blend += dt * 0.25;
                    if self.lissa_blend >= 1.0 {
                        self.lissa_blend -= 1.0;
                        self.lissa_mode_idx = (self.lissa_mode_idx + 1) % 4;
                    }
                }
            }
            LanternStyle::Chladni => self.step_chladni(energy, dt, is_onset),
            LanternStyle::Spirograph => {
                let target_d = if energy > 0.04 { 7.5 + energy * 11.5 } else { 5.5 };
                step_spring(&mut self.spiro_d, &mut self.spiro_d_vel, target_d, 16.0, 0.72, dt);
                if energy > 0.04 {
                    self.spiro_spin += dt * (0.35 + energy * 1.15);
                }
            }
            LanternStyle::Lorenz => self.step_lorenz(energy, dt),
            LanternStyle::Phyllotaxis => {
                step_spring(&mut self.phyllo_pulse, &mut self.phyllo_vel, energy, 18.0, 0.72, dt);
                if energy > 0.04 {
                    self.phyllo_wave_phase += dt * (4.0 + energy * 7.5);
                }
            }
            LanternStyle::Fourier => self.step_fourier(energy, dt),
            LanternStyle::ClassicRing => {}
        }
    }

    fn step_word_plotter(&mut self, card_text: &str, energy: f32, dt: f32) {
        const HOLD_SECS: f32 = 2.0;
        const FADE_SECS: f32 = 0.85;

        let next_tokens: Vec<String> = card_text
            .split_whitespace()
            .map(|raw| {
                raw.trim_matches(|c: char| !c.is_ascii_alphanumeric())
                    .to_ascii_lowercase()
            })
            .filter(|w| !w.is_empty())
            .collect();
        let lcp = self
            .prev_tokens
            .iter()
            .zip(next_tokens.iter())
            .take_while(|(a, b)| a == b)
            .count();
        for clean in &next_tokens[lcp..] {
            if let Some(shape) = ShapeId::from_word(clean) {
                self.enqueue_word_shape(shape, true);
            }
        }
        self.prev_tokens = next_tokens;

        // Keep plotting the iconic DRAFTR mark while speaking if no keyword is active/queued.
        if energy > 0.08 && self.word_job.phase == PlotPhase::Idle && self.pending_shape.is_none() {
            self.enqueue_word_shape(ShapeId::Draftr, false);
        }

        // If a real spoken keyword is waiting while fallback DRAFTR is holding, shorten its hold.
        if self.current_shape == Some(ShapeId::Draftr) && self.pending_shape.is_some() {
            if let PlotPhase::Holding { elapsed, duration } = self.word_job.phase {
                self.word_job.phase = PlotPhase::Holding {
                    elapsed,
                    duration: duration.min(elapsed + 0.35),
                };
            }
        }

        let finished = self.word_job.step(dt, energy, HOLD_SECS, FADE_SECS);
        if finished {
            self.current_shape = None;
            if let Some(next_shape) = self.pending_shape.take() {
                self.current_shape = Some(next_shape);
                self.word_job.start(next_shape.strokes(), next_shape.label());
            }
        }
    }

    fn enqueue_word_shape(&mut self, shape: ShapeId, is_keyword: bool) {
        if self.word_job.phase == PlotPhase::Idle {
            self.current_shape = Some(shape);
            self.word_job.start(shape.strokes(), shape.label());
            return;
        }
        if self.current_shape == Some(shape)
            && !matches!(self.word_job.phase, PlotPhase::Fading { .. })
        {
            return;
        }
        if self.pending_shape == Some(shape) {
            return;
        }
        self.pending_shape = Some(shape);

        // If holding the fallback DRAFTR logo and a real spoken keyword arrived,
        // shorten the remaining fallback hold so the spoken icon appears promptly after a smooth fade.
        if is_keyword && self.current_shape == Some(ShapeId::Draftr) {
            if let PlotPhase::Holding { elapsed, duration } = self.word_job.phase {
                self.word_job.phase = PlotPhase::Holding {
                    elapsed,
                    duration: duration.min(elapsed + 0.35),
                };
            }
        }
    }

    fn step_letter_plotter(&mut self, card_text: &str, energy: f32, dt: f32) {
        const HOLD_SECS: f32 = 0.45;
        const FADE_SECS: f32 = 0.25;

        let next_tokens: Vec<String> = card_text
            .split_whitespace()
            .map(|raw| {
                raw.chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .map(|c| c.to_ascii_uppercase())
                    .collect::<String>()
            })
            .filter(|w| !w.is_empty())
            .collect();
        let lcp = self
            .prev_tokens
            .iter()
            .zip(next_tokens.iter())
            .take_while(|(a, b)| a == b)
            .count();
        for word in &next_tokens[lcp..] {
            let tag: String = word.chars().take(8).collect();
            for ch in word.chars().take(7) {
                if !glyph_strokes(ch).is_empty() && self.letter_queue.len() < 24 {
                    self.letter_queue.push_back((ch, tag.clone()));
                }
            }
        }
        self.prev_tokens = next_tokens;

        if self.letter_job.phase == PlotPhase::Idle && self.letter_queue.is_empty() && energy > 0.08 {
            for ch in ['D', 'R', 'A', 'F', 'T', 'R'] {
                self.letter_queue.push_back((ch, "DRAFTR".to_owned()));
            }
        }

        if self.letter_job.phase == PlotPhase::Idle {
            if let Some((ch, tag)) = self.letter_queue.pop_front() {
                self.letter_job.start(glyph_strokes(ch), tag);
            }
        }

        let finished = self.letter_job.step(dt, energy, HOLD_SECS, FADE_SECS);
        if finished {
            if let Some((ch, tag)) = self.letter_queue.pop_front() {
                self.letter_job.start(glyph_strokes(ch), tag);
            }
        }
    }

    fn step_cad_plotter(&mut self, energy: f32, dt: f32) {
        const HOLD_SECS: f32 = 2.0;
        const FADE_SECS: f32 = 0.85;

        if self.cad_job.phase == PlotPhase::Idle && energy > 0.06 {
            let (label, strokes) = cad_blueprint(self.cad_idx);
            self.cad_idx = (self.cad_idx + 1) % 5;
            self.cad_job.start(strokes, label);
        }

        let finished = self.cad_job.step(dt, energy, HOLD_SECS, FADE_SECS);
        if finished && energy > 0.04 {
            let (label, strokes) = cad_blueprint(self.cad_idx);
            self.cad_idx = (self.cad_idx + 1) % 5;
            self.cad_job.start(strokes, label);
        }
    }

    fn step_chladni(&mut self, energy: f32, dt: f32, is_onset: bool) {
        const MODES: [(f32, f32); 4] = [(2.0, 3.0), (3.0, 5.0), (2.0, 5.0), (3.0, 4.0)];
        if is_onset && energy > 0.45 {
            self.chladni_mode_idx = (self.chladni_mode_idx + 1) % MODES.len();
        }
        let (n, m) = MODES[self.chladni_mode_idx];
        let active = energy > 0.04;
        let relax = 1.0 - (-dt / 0.6).exp();
        for (i, g) in self.chladni_grains.iter_mut().enumerate() {
            if active {
                let eps = 0.025;
                let eval_f = |x: f32, y: f32| -> f32 {
                    ((n * PI * x).cos() * (m * PI * y).cos()
                        - (m * PI * x).cos() * (n * PI * y).cos())
                        .abs()
                };
                let f0 = eval_f(g.x, g.y);
                let gx = (eval_f(g.x + eps, g.y) - f0) / eps;
                let gy = (eval_f(g.x, g.y + eps) - f0) / eps;
                let step = dt * (0.45 + energy * 0.9);
                let jitter = self.onset * 0.04;
                g.x -= gx * step * 0.14 + (self.time_accum * 23.0 + i as f32).sin() * jitter * dt * 10.0;
                g.y -= gy * step * 0.14 + (self.time_accum * 27.0 + i as f32).cos() * jitter * dt * 10.0;
            } else {
                g.x += (g.home_x - g.x) * relax;
                g.y += (g.home_y - g.y) * relax;
            }
            if !g.x.is_finite() || !g.y.is_finite() {
                g.x = g.home_x;
                g.y = g.home_y;
            } else {
                let mag = g.x.hypot(g.y);
                if mag > 0.94 {
                    g.x = (g.x / mag) * 0.94;
                    g.y = (g.y / mag) * 0.94;
                }
            }
        }
    }

    fn step_lorenz(&mut self, energy: f32, dt: f32) {
        let rho = 24.0 + energy * 7.5;
        let sigma = 10.0_f32;
        let beta = 8.0 / 3.0_f32;
        let l_step = dt * (0.28 + energy * 0.95);
        let deriv = |x: f32, y: f32, z: f32| -> (f32, f32, f32) {
            (sigma * (y - x), x * (rho - z) - y, x * y - beta * z)
        };
        let (k1x, k1y, k1z) = deriv(self.lorenz_x, self.lorenz_y, self.lorenz_z);
        let mx = self.lorenz_x + k1x * l_step * 0.5;
        let my = self.lorenz_y + k1y * l_step * 0.5;
        let mz = self.lorenz_z + k1z * l_step * 0.5;
        let (k2x, k2y, k2z) = deriv(mx, my, mz);
        self.lorenz_x += k2x * l_step;
        self.lorenz_y += k2y * l_step;
        self.lorenz_z += k2z * l_step;

        if !self.lorenz_x.is_finite()
            || !self.lorenz_y.is_finite()
            || !self.lorenz_z.is_finite()
            || self.lorenz_x.abs() + self.lorenz_y.abs() + self.lorenz_z.abs() > 200.0
        {
            self.lorenz_x = 0.1;
            self.lorenz_y = 0.0;
            self.lorenz_z = 20.0;
            self.lorenz_trail.clear();
        } else {
            if self.lorenz_trail.len() >= 160 {
                self.lorenz_trail.pop_front();
            }
            self.lorenz_trail.push_back([self.lorenz_x, self.lorenz_y, self.lorenz_z]);
        }
        self.lorenz_spin += dt * (0.18 + energy * 0.45);
    }

    fn step_fourier(&mut self, energy: f32, dt: f32) {
        self.fourier_phase += dt * (1.1 + energy * 2.4);
        let harmonics = [
            (1.0_f32, 12.0 + energy * 4.5),
            (-2.0, 5.5 + energy * 4.2),
            (3.0, 3.5 + energy * 3.8),
            (-5.0, 2.0 + energy * 3.0),
            (7.0, 1.2 + self.onset * 2.4),
        ];
        let mut x = 0.0_f32;
        let mut y = 0.0_f32;
        for (freq, rad) in harmonics {
            x += (self.fourier_phase * freq).cos() * rad;
            y += (self.fourier_phase * freq).sin() * rad;
        }
        if x.is_finite() && y.is_finite() {
            if self.fourier_trail.len() >= 120 {
                self.fourier_trail.pop_front();
            }
            self.fourier_trail.push_back([x, y]);
        }
    }

    /// Paint the active voice indicator inside an `size × size` square centered at `center`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        painter: &egui::Painter,
        center: Pos2,
        size: f32,
        style: LanternStyle,
        energy: f32,
        t: f32,
        animated: bool,
        pal: &VoicePalette,
    ) {
        let energy = if energy.is_finite() { energy.clamp(0.0, 1.0) } else { 0.0 };
        let t = if t.is_finite() { t } else { 0.0 };
        let scale = (size / 84.0).max(0.25);
        match style {
            LanternStyle::WordPlotter => {
                draw_plotter_job(painter, center, scale, &self.word_job, energy, animated, pal, 19.0, 17.0, 46.0, 44.0, 2.0);
            }
            LanternStyle::LetterPlotter => {
                draw_plotter_job(painter, center, scale, &self.letter_job, energy, animated, pal, 24.0, 19.0, 36.0, 40.0, 2.4);
            }
            LanternStyle::CadPlotter => {
                draw_plotter_job(painter, center, scale, &self.cad_job, energy, animated, pal, 18.0, 17.0, 48.0, 44.0, 1.9);
            }
            LanternStyle::Lissajous => {
                draw_lissajous(painter, center, scale, self, energy, t, animated, pal);
            }
            LanternStyle::Chladni => {
                draw_chladni(painter, center, scale, self, energy, animated, pal);
            }
            LanternStyle::Spirograph => {
                draw_spirograph(painter, center, scale, self, energy, t, animated, pal);
            }
            LanternStyle::Lorenz => {
                draw_lorenz(painter, center, scale, self, energy, animated, pal);
            }
            LanternStyle::Phyllotaxis => {
                draw_phyllotaxis(painter, center, scale, self, energy, t, animated, pal);
            }
            LanternStyle::Fourier => {
                draw_fourier(painter, center, scale, self, energy, animated, pal);
            }
            LanternStyle::ClassicRing => {
                draw_classic_ring(painter, center, scale, energy, t, animated, pal);
            }
        }
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    let alpha = (a.clamp(0.0, 1.0) * f32::from(c.a())).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    crate::theme::blend(a, b, t.clamp(0.0, 1.0))
}

fn to_screen(center: Pos2, scale: f32, x: f32, y: f32) -> Pos2 {
    pos2(center.x + (x - 42.0) * scale, center.y + (y - 42.0) * scale)
}

fn draw_badge_tile(painter: &egui::Painter, center: Pos2, scale: f32, pal: &VoicePalette, with_grid: bool) {
    let rect = Rect::from_center_size(center, vec2(80.0 * scale, 80.0 * scale));
    let rounding = 18.0 * scale;
    painter.rect_filled(rect, rounding, pal.tile_bg);

    if with_grid {
        let clipped = painter.with_clip_rect(rect);
        let step = 10.0 * scale;
        for i in 1..8 {
            let offset = i as f32 * step;
            let x = rect.left() + offset;
            let y = rect.top() + offset;
            clipped.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(0.8 * scale, pal.grid));
            clipped.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(0.8 * scale, pal.grid));
        }
    }
    painter.rect_stroke(rect, rounding, Stroke::new(1.0 * scale, with_alpha(pal.border, 0.45)), StrokeKind::Inside);
}

#[allow(clippy::too_many_arguments)]
fn draw_plotter_job(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    job: &PlotJob,
    energy: f32,
    animated: bool,
    pal: &VoicePalette,
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
    stroke_w: f32,
) {
    draw_badge_tile(painter, center, scale, pal, true);

    // Fixed left & right Y-axis guide rails
    let rail_stroke = Stroke::new(1.5 * scale, with_alpha(pal.border, 0.45));
    painter.line_segment(
        [to_screen(center, scale, 10.5, 9.0), to_screen(center, scale, 10.5, 75.0)],
        rail_stroke,
    );
    painter.line_segment(
        [to_screen(center, scale, 73.5, 9.0), to_screen(center, scale, 73.5, 75.0)],
        rail_stroke,
    );

    let alpha = if animated { job.alpha() } else { 0.55 + energy * 0.45 };
    let map_norm = |pt: [f32; 2]| -> Pos2 { to_screen(center, scale, x0 + pt[0] * w, y0 + pt[1] * h) };

    if !animated {
        let col = with_alpha(pal.accent, alpha);
        let target_strokes = if job.strokes.is_empty() {
            ShapeId::Draftr.strokes()
        } else {
            job.strokes
        };
        for poly in target_strokes {
            let pts: Vec<Pos2> = poly.iter().copied().map(map_norm).collect();
            if pts.len() >= 2 {
                painter.add(egui::Shape::line(pts, Stroke::new(stroke_w * scale, col)));
            }
        }
        return;
    }

    if !job.label.is_empty() && alpha > 0.02 {
        painter.text(
            to_screen(center, scale, 15.0, 72.5),
            Align2::LEFT_BOTTOM,
            &job.label,
            FontId::monospace((8.0 * scale).max(7.0)),
            with_alpha(pal.muted, alpha.max(0.05)),
        );
    }

    // Completed inked segments
    if alpha > 0.02 {
        let done_stroke = Stroke::new(stroke_w * scale, with_alpha(pal.secondary, alpha));
        for seg in &job.completed {
            painter.line_segment(
                [map_norm([seg[0], seg[1]]), map_norm([seg[2], seg[3]])],
                done_stroke,
            );
        }

        // Live active segment up to pen head
        if job.phase == PlotPhase::Drawing && !job.hopping && job.stroke_idx < job.strokes.len() {
            let poly = job.strokes[job.stroke_idx];
            if job.seg_idx + 1 < poly.len() {
                let a = poly[job.seg_idx];
                painter.line_segment(
                    [map_norm(a), map_norm(job.pen_norm)],
                    Stroke::new(stroke_w * 1.1 * scale, pal.accent),
                );
            }
        }
    }

    // Corner vertex flash rings
    for &(pt, age) in &job.flashes {
        let p = (age / 0.35).clamp(0.0, 1.0);
        painter.circle_stroke(
            map_norm(pt),
            (1.5 + p * 3.0) * scale,
            Stroke::new(1.0 * scale, with_alpha(pal.accent, (1.0 - p) * 0.85)),
        );
    }

    // Sliding gantry bridge & carriage sled
    let pen_pos = map_norm(job.pen_norm);
    let bridge_y = pen_pos.y;
    painter.line_segment(
        [
            pos2(center.x - 32.0 * scale, bridge_y),
            pos2(center.x + 32.0 * scale, bridge_y),
        ],
        Stroke::new(2.1 * scale, with_alpha(pal.border, 0.72)),
    );
    for rx in [10.5_f32, 73.5_f32] {
        let cap_center = pos2(to_screen(center, scale, rx, 0.0).x, bridge_y);
        let cap_rect = Rect::from_center_size(cap_center, vec2(4.0 * scale, 5.2 * scale));
        painter.rect_filled(cap_rect, 1.0 * scale, pal.well_bg);
        painter.rect_stroke(cap_rect, 1.0 * scale, Stroke::new(0.9 * scale, pal.accent), StrokeKind::Inside);
    }

    let sled_rect = Rect::from_center_size(pen_pos, vec2(9.2 * scale, 9.2 * scale));
    painter.rect_filled(sled_rect, 2.2 * scale, pal.well_bg);
    painter.rect_stroke(sled_rect, 2.2 * scale, Stroke::new(1.2 * scale, pal.accent), StrokeKind::Inside);

    let pen_down = job.phase == PlotPhase::Drawing && !job.hopping;
    if pen_down {
        painter.circle_filled(pen_pos, 5.5 * scale, with_alpha(pal.accent, 0.32));
        painter.circle_filled(pen_pos, 2.2 * scale, pal.secondary);
    } else {
        painter.circle_stroke(pen_pos, 5.8 * scale, Stroke::new(0.9 * scale, with_alpha(pal.accent, 0.36)));
        painter.circle_filled(pen_pos, 1.7 * scale, pal.accent);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_lissajous(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    t: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    draw_badge_tile(painter, center, scale, pal, true);
    let cross_stroke = Stroke::new(0.8 * scale, with_alpha(pal.border, 0.28));
    painter.line_segment(
        [pos2(center.x - 34.0 * scale, center.y), pos2(center.x + 34.0 * scale, center.y)],
        cross_stroke,
    );
    painter.line_segment(
        [pos2(center.x, center.y - 34.0 * scale), pos2(center.x, center.y + 34.0 * scale)],
        cross_stroke,
    );

    const RATIOS: [(f32, f32); 4] = [(3.0, 2.0), (4.0, 3.0), (5.0, 4.0), (2.0, 1.0)];
    let (a, b, delta, amp) = if animated {
        let ra = RATIOS[anim.lissa_mode_idx];
        let rb = RATIOS[(anim.lissa_mode_idx + 1) % RATIOS.len()];
        (
            ra.0 + (rb.0 - ra.0) * anim.lissa_blend,
            ra.1 + (rb.1 - ra.1) * anim.lissa_blend,
            anim.lissa_phase,
            (22.0 + energy * 7.5) * scale,
        )
    } else {
        (3.0, 2.0, 0.85, 25.0 * scale)
    };

    let steps = 120;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let u = i as f32 / steps as f32 * TAU;
            pos2(
                center.x + (a * u + delta).sin() * amp,
                center.y + (b * u).sin() * amp,
            )
        })
        .collect();
    painter.add(egui::Shape::line(
        pts,
        Stroke::new(
            1.6 * scale,
            with_alpha(pal.accent, if animated { 0.34 + energy * 0.36 } else { 0.45 + energy * 0.55 }),
        ),
    ));

    if animated {
        let head_u = (t * (1.8 + energy * 2.6)) % TAU;
        let tail_len = 0.85_f32;
        let tail_steps = 24;
        for i in 0..tail_steps {
            let f1 = i as f32 / tail_steps as f32;
            let f2 = (i + 1) as f32 / tail_steps as f32;
            let u1 = head_u - tail_len * (1.0 - f1);
            let u2 = head_u - tail_len * (1.0 - f2);
            let p1 = pos2(center.x + (a * u1 + delta).sin() * amp, center.y + (b * u1).sin() * amp);
            let p2 = pos2(center.x + (a * u2 + delta).sin() * amp, center.y + (b * u2).sin() * amp);
            painter.line_segment(
                [p1, p2],
                Stroke::new((1.2 + f2 * 1.4) * scale, with_alpha(pal.secondary, f2 * (0.45 + energy * 0.55))),
            );
        }
        let head = pos2(
            center.x + (a * head_u + delta).sin() * amp,
            center.y + (b * head_u).sin() * amp,
        );
        painter.circle_filled(head, (2.3 + energy * 1.1) * scale, pal.secondary);
    }
}

fn draw_chladni(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    let plate_r = 36.5 * scale;
    painter.circle_filled(center, plate_r, pal.well_bg);
    painter.circle_stroke(center, plate_r, Stroke::new(1.3 * scale, with_alpha(pal.border, 0.55)));

    const MODES: [(f32, f32); 4] = [(2.0, 3.0), (3.0, 5.0), (2.0, 5.0), (3.0, 4.0)];
    let (n, m) = MODES[anim.chladni_mode_idx];
    for g in &anim.chladni_grains {
        let (gx, gy) = if animated { (g.x, g.y) } else { (g.home_x, g.home_y) };
        let val = ((n * PI * gx).cos() * (m * PI * gy).cos()
            - (m * PI * gx).cos() * (n * PI * gy).cos())
            .abs();
        let on_node = (1.0 - val * 2.5).max(0.0);
        let alpha = if animated {
            0.28 + on_node * 0.72
        } else {
            0.25 + on_node * 0.55 * (0.4 + energy * 0.6)
        };
        let col = if on_node > 0.68 {
            mix_color(pal.accent, pal.secondary, (on_node - 0.68) / 0.32)
        } else {
            pal.accent
        };
        painter.circle_filled(
            pos2(center.x + gx * 31.0 * scale, center.y + gy * 31.0 * scale),
            (1.05 + on_node * 0.75) * scale,
            with_alpha(col, alpha),
        );
    }
}

fn draw_spirograph(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    t: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    draw_badge_tile(painter, center, scale, pal, true);
    let r_big = 21.0 * scale;
    let r_small = 6.0 * scale;
    let d = (if animated { anim.spiro_d } else { 11.5 }) * scale;
    let rot = if animated { anim.spiro_spin } else { 0.0 };
    let max_theta = PI * 4.0;
    let steps = 150;
    let ratio = (r_big - r_small) / r_small;

    let pts1: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let th = i as f32 / steps as f32 * max_theta;
            let x = (r_big - r_small) * (th + rot).cos() + d * (ratio * th - rot).cos();
            let y = (r_big - r_small) * (th + rot).sin() - d * (ratio * th - rot).sin();
            pos2(center.x + x, center.y + y)
        })
        .collect();
    painter.add(egui::Shape::line(
        pts1,
        Stroke::new(
            1.5 * scale,
            with_alpha(pal.accent, if animated { 0.8 } else { 0.45 + energy * 0.55 }),
        ),
    ));

    if animated {
        let d2 = d * 0.72;
        let pts2: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let th = i as f32 / steps as f32 * max_theta;
                let x = (r_big - r_small) * (th - rot * 0.6).cos() + d2 * (ratio * th + rot).cos();
                let y = (r_big - r_small) * (th - rot * 0.6).sin() - d2 * (ratio * th + rot).sin();
                pos2(center.x + x, center.y + y)
            })
            .collect();
        painter.add(egui::Shape::line(
            pts2,
            Stroke::new(1.1 * scale, with_alpha(pal.secondary, 0.25 + energy * 0.55)),
        ));

        let head_t = t * (2.6 + energy * 3.8);
        let hx = (r_big - r_small) * (head_t + rot).cos() + d * (ratio * head_t - rot).cos();
        let hy = (r_big - r_small) * (head_t + rot).sin() - d * (ratio * head_t - rot).sin();
        painter.circle_filled(
            pos2(center.x + hx, center.y + hy),
            (2.2 + energy * 0.9) * scale,
            pal.secondary,
        );
    }
}

fn draw_lorenz(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    let plate_r = 36.5 * scale;
    painter.circle_filled(center, plate_r, pal.well_bg);
    painter.circle_stroke(center, plate_r, Stroke::new(1.2 * scale, with_alpha(pal.border, 0.48)));
    let clipped = painter.with_clip_rect(Rect::from_center_size(center, vec2(72.0 * scale, 72.0 * scale)));

    if !animated {
        let pts: Vec<Pos2> = (0..=80)
            .map(|i| {
                let u = i as f32 / 80.0 * TAU;
                pos2(center.x + 24.0 * scale * u.sin(), center.y + 14.0 * scale * (2.0 * u).sin())
            })
            .collect();
        clipped.add(egui::Shape::line(
            pts,
            Stroke::new(1.8 * scale, with_alpha(pal.accent, 0.4 + energy * 0.6)),
        ));
        return;
    }

    let c_spin = anim.lorenz_spin.cos();
    let s_spin = anim.lorenz_spin.sin();
    let len = anim.lorenz_trail.len();
    if len < 2 {
        return;
    }
    let proj = |p: [f32; 3]| -> Pos2 {
        let x = (p[0] * c_spin - p[1] * s_spin) * 1.12 * scale;
        let y = -(p[2] - 25.0) * 1.12 * scale;
        pos2(center.x + x, center.y + y)
    };
    for i in 1..len {
        let f = i as f32 / len as f32;
        let col = if f > 0.8 {
            mix_color(pal.accent, pal.secondary, (f - 0.8) / 0.2)
        } else {
            pal.accent
        };
        clipped.line_segment(
            [proj(anim.lorenz_trail[i - 1]), proj(anim.lorenz_trail[i])],
            Stroke::new((0.8 + f * 1.4) * scale, with_alpha(col, f * (0.4 + energy * 0.55))),
        );
    }
    if let Some(&last) = anim.lorenz_trail.back() {
        clipped.circle_filled(proj(last), (2.2 + energy * 1.1) * scale, pal.secondary);
    }
}

fn draw_phyllotaxis(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    t: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    draw_badge_tile(painter, center, scale, pal, true);
    let n = 108_usize;
    let golden_angle = 2.3999632 + if animated { (t * 1.6).sin() * energy * 0.008 } else { 0.0 };
    let max_r = (if animated { 23.5 + anim.phyllo_pulse * 8.0 } else { 27.5 }) * scale;

    for i in 0..n {
        let frac = i as f32 / n as f32;
        let theta = i as f32 * golden_angle;
        let base_r = frac.sqrt() * max_r;
        let wave = if animated {
            (frac * 9.0 - anim.phyllo_wave_phase).sin().max(0.0) * energy
        } else {
            0.0
        };
        let r = base_r + wave * 2.2 * scale;
        let dot_pos = pos2(center.x + theta.cos() * r, center.y + theta.sin() * r);
        let dot_r = (0.95 + (1.0 - frac * 0.45) * 0.85 + wave * 0.85) * scale;
        let col = if wave > 0.35 {
            mix_color(pal.accent, pal.secondary, (wave - 0.35) / 0.65)
        } else {
            pal.accent
        };
        let alpha = if animated {
            0.35 + (1.0 - frac) * 0.35 + wave * 0.3
        } else {
            0.35 + (1.0 - frac) * 0.4 + energy * 0.25
        };
        painter.circle_filled(dot_pos, dot_r, with_alpha(col, alpha));
    }
}

fn draw_fourier(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    draw_badge_tile(painter, center, scale, pal, true);
    let clipped = painter.with_clip_rect(Rect::from_center_size(center, vec2(78.0 * scale, 78.0 * scale)));
    if !animated {
        for rr in [11.0_f32, 19.0, 27.0] {
            clipped.circle_stroke(
                center,
                rr * scale,
                Stroke::new(1.2 * scale, with_alpha(pal.accent, 0.35 + energy * 0.5)),
            );
        }
        clipped.circle_filled(center, (3.5 + energy * 2.5) * scale, pal.secondary);
        return;
    }

    let len = anim.fourier_trail.len();
    for i in 1..len {
        let f = i as f32 / len as f32;
        let p0 = pos2(
            center.x + anim.fourier_trail[i - 1][0] * scale,
            center.y + anim.fourier_trail[i - 1][1] * scale,
        );
        let p1 = pos2(
            center.x + anim.fourier_trail[i][0] * scale,
            center.y + anim.fourier_trail[i][1] * scale,
        );
        let col = if f > 0.75 { pal.secondary } else { pal.accent };
        clipped.line_segment([p0, p1], Stroke::new((1.0 + f * 1.1) * scale, with_alpha(col, f * 0.85)));
    }

    let harmonics = [
        (1.0_f32, 12.0 + energy * 4.5),
        (-2.0, 5.5 + energy * 4.2),
        (3.0, 3.5 + energy * 3.8),
        (-5.0, 2.0 + energy * 3.0),
        (7.0, 1.2 + anim.onset * 2.4),
    ];
    let mut x = 0.0_f32;
    let mut y = 0.0_f32;
    for (freq, rad) in harmonics {
        let nx = x + (anim.fourier_phase * freq).cos() * rad;
        let ny = y + (anim.fourier_phase * freq).sin() * rad;
        let c_pos = pos2(center.x + x * scale, center.y + y * scale);
        let n_pos = pos2(center.x + nx * scale, center.y + ny * scale);
        clipped.circle_stroke(c_pos, rad * scale, Stroke::new(0.8 * scale, with_alpha(pal.border, 0.38)));
        clipped.line_segment([c_pos, n_pos], Stroke::new(1.1 * scale, with_alpha(pal.accent, 0.75)));
        x = nx;
        y = ny;
    }
    clipped.circle_filled(
        pos2(center.x + x * scale, center.y + y * scale),
        2.3 * scale,
        pal.secondary,
    );
}

fn draw_classic_ring(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    energy: f32,
    t: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    if !animated {
        painter.circle_stroke(
            center,
            31.0 * scale,
            Stroke::new(1.8 * scale, with_alpha(pal.accent, 0.45 + energy * 0.55)),
        );
        for (i, size) in [6.0_f32, 11.0, 15.0, 11.0, 6.0].into_iter().enumerate() {
            let x = center.x + (-14.0 + i as f32 * 7.0) * scale;
            let h = (8.0 + energy * size * 0.4) * scale;
            painter.rect_filled(
                Rect::from_center_size(pos2(x, center.y), vec2(4.0 * scale, h)),
                2.0 * scale,
                with_alpha(pal.accent, 0.55 + energy * 0.45),
            );
        }
        return;
    }

    let points: Vec<Pos2> = (0..=48)
        .map(|step| {
            let angle = step as f32 / 48.0 * TAU;
            let wobble = energy
                * 0.75
                * (2.3 * (3.0 * angle + t * 4.4).sin() + 1.1 * (5.0 * angle - t * 3.2).sin());
            let radius = (31.0 + energy * 1.3 + wobble) * scale;
            center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(1.8 * scale, pal.accent)));
    for (i, size) in [6.0_f32, 11.0, 15.0, 11.0, 6.0].into_iter().enumerate() {
        let x = center.x + (-14.0 + i as f32 * 7.0) * scale;
        let half = 2.0 + energy * size * (0.85 + 0.15 * (t * 12.0 - i as f32 * 0.8).sin());
        painter.rect_filled(
            Rect::from_center_size(pos2(x, center.y), vec2(4.0 * scale, (2.0 * half + 4.0) * scale)),
            2.0 * scale,
            pal.accent,
        );
    }
}

/// Analytical damped harmonic oscillator matching `src/lantern.rs`.
fn step_spring(pos: &mut f32, vel: &mut f32, target: f32, omega: f32, zeta: f32, dt: f32) {
    let dt = dt.clamp(0.0, 0.05);
    if dt <= 0.0 {
        return;
    }
    let zeta = zeta.clamp(0.2, 1.0);
    let x0 = *pos - target;
    let v0 = *vel;
    let decay = (-zeta * omega * dt).exp();
    if zeta < 1.0 {
        let wd = omega * (1.0 - zeta * zeta).sqrt();
        let sin = (wd * dt).sin();
        let cos = (wd * dt).cos();
        let c2 = (v0 + zeta * omega * x0) / wd;
        let x = decay * (x0 * cos + c2 * sin);
        let v = decay * ((c2 * wd - zeta * omega * x0) * cos - (x0 * wd + zeta * omega * c2) * sin);
        *pos = target + x;
        *vel = v;
    } else {
        let c2 = v0 + omega * x0;
        let x = decay * (x0 + c2 * dt);
        let v = decay * (v0 - omega * c2 * dt);
        *pos = target + x;
        *vel = v;
    }
    if (*pos - target).abs() < 0.0005 && vel.abs() < 0.005 {
        *pos = target;
        *vel = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeId;

    fn relative_luminance(c: Color32) -> f64 {
        fn lin(v: u8) -> f64 {
            let s = f64::from(v) / 255.0;
            if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        }
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let l1 = relative_luminance(a);
        let l2 = relative_luminance(b);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn default_is_word_plotter_and_all_styles_round_trip() {
        assert_eq!(LanternStyle::default(), LanternStyle::WordPlotter);
        assert_eq!(LanternStyle::ALL.len(), 10);
        for style in LanternStyle::ALL {
            assert_eq!(LanternStyle::from_id(style.id()), Some(style));
            assert_eq!(LanternStyle::from_id(style.label()), Some(style));
            assert!(!style.label().is_empty());
            assert!(!style.description().is_empty());
            assert!(style.label().is_ascii());
        }
        assert_eq!(LanternStyle::from_id("unknown"), None);
    }

    #[test]
    fn word_plotter_draws_fast_holds_two_seconds_fades_slowly_and_queues_next() {
        let mut anim = VoiceAnimState::default();

        // Start speaking "rocket"
        anim.step(LanternStyle::WordPlotter, "launch a rocket", 0.7, 0.02, true);
        assert_eq!(anim.current_shape, Some(ShapeId::Rocket));
        assert_eq!(anim.word_job.phase, PlotPhase::Drawing);

        // Should finish drawing briskly (< 0.9s)
        let mut t = 0.0;
        while anim.word_job.phase == PlotPhase::Drawing && t < 0.9 {
            anim.step(LanternStyle::WordPlotter, "launch a rocket", 0.7, 0.02, true);
            t += 0.02;
        }
        assert!(
            matches!(anim.word_job.phase, PlotPhase::Holding { .. }),
            "expected Drawing -> Holding within 0.9s, got {:?} at t={t:.2}",
            anim.word_job.phase
        );
        assert!((anim.word_job.alpha() - 1.0).abs() < 1e-4);

        // Append "coffee" mid-hold -> queues without cutting off rocket's 2s viewing window
        anim.step(LanternStyle::WordPlotter, "launch a rocket and coffee", 0.6, 0.02, true);
        assert_eq!(anim.current_shape, Some(ShapeId::Rocket));
        assert_eq!(anim.pending_shape, Some(ShapeId::Coffee));

        // Hold must stay at full opacity across ~1.8s (near the 2.0s hold)
        for _ in 0..90 {
            anim.step(LanternStyle::WordPlotter, "launch a rocket and coffee", 0.1, 0.02, true);
        }
        assert!(matches!(anim.word_job.phase, PlotPhase::Holding { .. }));
        assert!((anim.word_job.alpha() - 1.0).abs() < 1e-4);

        // Advance past 2.0s into Fading (~0.85s)
        for _ in 0..20 {
            anim.step(LanternStyle::WordPlotter, "launch a rocket and coffee", 0.0, 0.02, true);
        }
        assert!(matches!(anim.word_job.phase, PlotPhase::Fading { .. }));
        let mid_fade_alpha = anim.word_job.alpha();
        assert!(mid_fade_alpha > 0.05 && mid_fade_alpha < 0.95);

        // Complete fade -> automatically starts drawing queued "coffee" (never re-triggering "rocket")
        for _ in 0..40 {
            anim.step(LanternStyle::WordPlotter, "launch a rocket and coffee", 0.0, 0.02, true);
        }
        assert_eq!(anim.current_shape, Some(ShapeId::Coffee));
        assert_eq!(anim.pending_shape, None);
    }

    #[test]
    fn letter_plotter_enqueues_new_words_only_and_handles_stt_revisions() {
        let mut anim = VoiceAnimState::default();
        anim.step(LanternStyle::LetterPlotter, "go", 0.6, 0.02, true);
        assert_eq!(anim.letter_job.label, "GO");
        assert_eq!(anim.letter_queue.len(), 1); // 'G' started, 'O' queued
        anim.step(LanternStyle::LetterPlotter, "go", 0.6, 0.02, true);
        assert_eq!(anim.letter_queue.len(), 1); // does not re-queue "go"

        // Word-plotter STT revision tests: shrinking trailing word must not re-trigger earlier keyword;
        // revising trailing partial word ("roc" -> "rocket") must trigger the keyword.
        let mut wanim = VoiceAnimState::default();
        wanim.step(LanternStyle::WordPlotter, "launch a rocket in", 0.7, 0.02, true);
        assert_eq!(wanim.current_shape, Some(ShapeId::Rocket));
        for _ in 0..200 {
            wanim.step(LanternStyle::WordPlotter, "launch a rocket in", 0.0, 0.02, true);
        }
        assert_eq!(wanim.word_job.phase, PlotPhase::Idle);
        // Shrink removes "in": must NOT re-trigger "rocket" or "launch".
        wanim.step(LanternStyle::WordPlotter, "launch a rocket", 0.0, 0.02, true);
        assert_eq!(wanim.word_job.phase, PlotPhase::Idle);
        // Revise partial trailing word "co" -> "coffee": MUST queue Coffee and transition cleanly.
        wanim.step(LanternStyle::WordPlotter, "launch a rocket co", 0.6, 0.02, true);
        wanim.step(LanternStyle::WordPlotter, "launch a rocket coffee", 0.6, 0.02, true);
        assert_eq!(wanim.pending_shape, Some(ShapeId::Coffee));
        for _ in 0..90 {
            wanim.step(LanternStyle::WordPlotter, "launch a rocket coffee", 0.0, 0.02, true);
        }
        assert_eq!(wanim.current_shape, Some(ShapeId::Coffee));
    }

    #[test]
    fn lorenz_and_chladni_stay_finite_under_extreme_inputs() {
        let mut anim = VoiceAnimState::default();
        for i in 0..500 {
            let energy = if i % 50 == 0 {
                f32::NAN
            } else if i % 37 == 0 {
                9.0
            } else {
                0.75
            };
            anim.step(LanternStyle::Lorenz, "", energy, 0.03, true);
            anim.step(LanternStyle::Chladni, "", energy, 0.03, true);
            assert!(anim.lorenz_x.is_finite() && anim.lorenz_y.is_finite() && anim.lorenz_z.is_finite());
            for g in &anim.chladni_grains {
                assert!(g.x.is_finite() && g.y.is_finite() && g.x.hypot(g.y) <= 0.95);
            }
        }
    }

    #[test]
    fn offscreen_render_all_styles_and_theme_contrast() {
        for theme in ThemeId::ALL {
            let p = theme.palette();
            let vp = VoicePalette::from_theme(&p);
            let name = theme.label();
            let sec_tile = contrast_ratio(vp.secondary, vp.tile_bg);
            let sec_well = contrast_ratio(vp.secondary, vp.well_bg);
            let mut_tile = contrast_ratio(vp.muted, vp.tile_bg);
            let acc_tile = contrast_ratio(vp.accent, vp.tile_bg);
            assert!(sec_tile >= 4.5, "{name}: secondary vs tile_bg = {sec_tile:.2}");
            assert!(sec_well >= 4.5, "{name}: secondary vs well_bg = {sec_well:.2}");
            assert!(mut_tile >= 4.5, "{name}: muted vs tile_bg = {mut_tile:.2}");
            assert!(acc_tile >= 3.0, "{name}: accent vs tile_bg = {acc_tile:.2}");
        }

        let ctx = egui::Context::default();
        for style in LanternStyle::ALL {
            for animated in [true, false] {
                let mut anim = VoiceAnimState::default();
                for step in 0..8 {
                    anim.step(style, "rocket launch", 0.65, 0.04, animated);
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(120.0, 120.0))),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                anim.draw(
                                    ui.painter(),
                                    pos2(60.0, 60.0),
                                    84.0,
                                    style,
                                    0.65,
                                    step as f32 * 0.04,
                                    animated,
                                    &VoicePalette::for_lantern(),
                                );
                            });
                        },
                    );
                }
            }
        }
    }
}
