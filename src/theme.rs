//! Colour schemes and layouts. Everything here can change while the app runs.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};
use serde::{Deserialize, Serialize};

/// Distinct generative canvas craft motif painted behind elevated machined cards.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum CanvasMotif {
    #[default]
    None,
    DraftingGrid,
    BeaconFresnel,
    AcousticSchematic,
    TopographicContours,
    IsometricDraft,
    GoldenRatioPlate,
    SeigaihaWaves,
    CymaticIsobars,
    HarmonicConstellation,
    InkyVellumDots,
    WoodcutPress,
    LiquidLightShow,
    /// Command deck's rings around its character.
    DeckArcs,
    /// The Line: flat color, no pattern anywhere.
    Plain,
}

/// Physical surface material texture decoupled from `CanvasMotif` so each of the 8 blind-tested
/// studio themes pairs its winning palette, material grain, and architectural/acoustic artwork.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum MaterialTexture {
    #[default]
    None,
    CopperplateStipple,
    BrushedMetal,
    WoodLeather,
    VellumFiber,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ThemeId {
    ClassicBlueprint,
    BlueprintPaper,
    CadSlate,
    CadPaper,
    GraphiteDesk,
    VellumGraph,
    WarmCharcoal,
    Paper,
    Midnight,
    Sage,
    HighContrast,
    Espresso,
    Nordic,
    Plum,
    Ocean,
    Obsidian,
    Mist,
    Blossom,
    AtelierObsidian,
    AtelierCobalt,
    AtelierSpruce,
    ArchivalVellum,
    LinenPress,
    LimestoneStudio,
    MidnightBeacon,
    #[serde(alias = "GildedHarbor")]
    WoodcutParchment,
    KanagawaWave,
    RosePine,
    MochaVelvet,
    PrismTrip,
    FlexokiPaper,
    RoseDawn,
    TitaniumBlack,
    WalnutBrass,
    #[serde(alias = "CypressJade")]
    ArcticFjord,
    #[serde(alias = "CeramicDaylight")]
    GildedLedger,
    CottonPress,
    #[serde(alias = "AlabasterStone")]
    RoseQuartz,
    #[serde(alias = "SageMineral")]
    KilnClay,
}

impl ThemeId {
    /// Clean, zero-bloat 8-theme Tactile 3D Studio shelf (4 Dark + 4 Light) calibrated from 140
    /// blind A/B preference matchups. High contrast lives in its own Accessibility switch.
    pub const CURATED: [ThemeId; 8] = [
        ThemeId::MidnightBeacon,
        ThemeId::TitaniumBlack,
        ThemeId::ArcticFjord,
        ThemeId::WalnutBrass,
        ThemeId::GildedLedger,
        ThemeId::RoseQuartz,
        ThemeId::CottonPress,
        ThemeId::KilnClay,
    ];

    pub const ALL: [ThemeId; 39] = [
        ThemeId::MidnightBeacon,
        ThemeId::TitaniumBlack,
        ThemeId::ArcticFjord,
        ThemeId::WalnutBrass,
        ThemeId::GildedLedger,
        ThemeId::RoseQuartz,
        ThemeId::CottonPress,
        ThemeId::KilnClay,
        ThemeId::AtelierObsidian,
        ThemeId::KanagawaWave,
        ThemeId::RosePine,
        ThemeId::MochaVelvet,
        ThemeId::PrismTrip,
        ThemeId::FlexokiPaper,
        ThemeId::WoodcutParchment,
        ThemeId::RoseDawn,
        ThemeId::HighContrast,
        ThemeId::AtelierCobalt,
        ThemeId::AtelierSpruce,
        ThemeId::ArchivalVellum,
        ThemeId::LinenPress,
        ThemeId::LimestoneStudio,
        ThemeId::ClassicBlueprint,
        ThemeId::BlueprintPaper,
        ThemeId::CadSlate,
        ThemeId::CadPaper,
        ThemeId::GraphiteDesk,
        ThemeId::VellumGraph,
        ThemeId::WarmCharcoal,
        ThemeId::Paper,
        ThemeId::Midnight,
        ThemeId::Sage,
        ThemeId::Espresso,
        ThemeId::Nordic,
        ThemeId::Plum,
        ThemeId::Ocean,
        ThemeId::Obsidian,
        ThemeId::Mist,
        ThemeId::Blossom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::ClassicBlueprint => "Classic blueprint",
            ThemeId::BlueprintPaper => "Blueprint paper",
            ThemeId::CadSlate => "CAD slate",
            ThemeId::CadPaper => "CAD paper",
            ThemeId::GraphiteDesk => "Graphite desk",
            ThemeId::VellumGraph => "Vellum graph",
            ThemeId::WarmCharcoal => "Warm charcoal",
            ThemeId::Paper => "Paper",
            ThemeId::Midnight => "Midnight",
            ThemeId::Sage => "Sage",
            ThemeId::HighContrast => "High contrast",
            ThemeId::Espresso => "Espresso",
            ThemeId::Nordic => "Nordic",
            ThemeId::Plum => "Plum",
            ThemeId::Ocean => "Ocean",
            ThemeId::Obsidian => "Obsidian",
            ThemeId::Mist => "Mist",
            ThemeId::Blossom => "Blossom",
            ThemeId::AtelierObsidian => "Atelier obsidian",
            ThemeId::AtelierCobalt => "Atelier cobalt",
            ThemeId::AtelierSpruce => "Atelier spruce",
            ThemeId::ArchivalVellum => "Archival vellum",
            ThemeId::LinenPress => "Linen press",
            ThemeId::LimestoneStudio => "Limestone studio",
            ThemeId::MidnightBeacon => "Midnight beacon",
            ThemeId::WoodcutParchment => "Woodcut parchment",
            ThemeId::KanagawaWave => "Kanagawa wave",
            ThemeId::RosePine => "Rose pine",
            ThemeId::MochaVelvet => "Mocha velvet",
            ThemeId::PrismTrip => "Prism trip",
            ThemeId::FlexokiPaper => "Flexoki paper",
            ThemeId::RoseDawn => "Rose dawn",
            ThemeId::TitaniumBlack => "Titanium black",
            ThemeId::WalnutBrass => "Walnut & brass",
            ThemeId::ArcticFjord => "Arctic fjord",
            ThemeId::GildedLedger => "Gilded ledger",
            ThemeId::CottonPress => "Cotton press",
            ThemeId::RoseQuartz => "Rose quartz",
            ThemeId::KilnClay => "Kiln clay",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            ThemeId::MidnightBeacon => "Prussian slate & burnished gold · copperplate stipple & Fresnel compass",
            ThemeId::TitaniumBlack => "Brushed Space Black titanium & studio cobalt · topographic terrain contours",
            ThemeId::ArcticFjord => "Abyssal fjord slate & glacial cyan · 30° isometric axonometric mesh",
            ThemeId::WalnutBrass => "Roasted walnut leather & brushed copper · Vitruvian golden-ratio plate",
            ThemeId::GildedLedger => "Ledger cream & antique bronze · copperplate stipple & woodcut press",
            ThemeId::RoseQuartz => "Blush archival paper & mulberry lacquer · morocco grain & golden-ratio plate",
            ThemeId::CottonPress => "300gsm calendered rag & vermilion ink · Fresnel optical compass",
            ThemeId::KilnClay => "Bisque stoneware paper & kiln terracotta · Draftr caliper & dB schematic",
            ThemeId::AtelierObsidian => "Warm obsidian charcoal · drafting grid",
            ThemeId::KanagawaWave => "Hokusai sumi-ink & bronze · Seigaiha waves",
            ThemeId::RosePine => "Twilight velvet & rose-gold · cymatic isobars",
            ThemeId::MochaVelvet => "Soothing pastel mocha · harmonic dot-matrix",
            ThemeId::PrismTrip => "Mycelium sketches, fractals & sticky notes · Kaleidoscope Lantern",
            ThemeId::FlexokiPaper => "Inky matte paper · architect dot grid",
            ThemeId::WoodcutParchment => "Archival cotton press · engraved woodcut rays",
            ThemeId::RoseDawn => "Warm daylight parchment · botanical cymatics",
            ThemeId::HighContrast => "Maximum WCAG AAA legibility",
            _ => "Legacy palette",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ThemeId::ClassicBlueprint => "blueprint",
            ThemeId::BlueprintPaper => "blueprint-paper",
            ThemeId::CadSlate => "cad-slate",
            ThemeId::CadPaper => "cad-paper",
            ThemeId::GraphiteDesk => "graphite",
            ThemeId::VellumGraph => "vellum",
            ThemeId::WarmCharcoal => "warm",
            ThemeId::Paper => "paper",
            ThemeId::Midnight => "midnight",
            ThemeId::Sage => "sage",
            ThemeId::HighContrast => "contrast",
            ThemeId::Espresso => "espresso",
            ThemeId::Nordic => "nordic",
            ThemeId::Plum => "plum",
            ThemeId::Ocean => "ocean",
            ThemeId::Obsidian => "obsidian",
            ThemeId::Mist => "mist",
            ThemeId::Blossom => "blossom",
            ThemeId::AtelierObsidian => "atelier-obsidian",
            ThemeId::AtelierCobalt => "atelier-cobalt",
            ThemeId::AtelierSpruce => "atelier-spruce",
            ThemeId::ArchivalVellum => "archival-vellum",
            ThemeId::LinenPress => "linen-press",
            ThemeId::LimestoneStudio => "limestone-studio",
            ThemeId::MidnightBeacon => "midnight-beacon",
            ThemeId::WoodcutParchment => "woodcut-parchment",
            ThemeId::KanagawaWave => "kanagawa-wave",
            ThemeId::RosePine => "rose-pine",
            ThemeId::MochaVelvet => "mocha-velvet",
            ThemeId::PrismTrip => "prism-trip",
            ThemeId::FlexokiPaper => "flexoki-paper",
            ThemeId::RoseDawn => "rose-dawn",
            ThemeId::TitaniumBlack => "titanium-black",
            ThemeId::WalnutBrass => "walnut-brass",
            ThemeId::ArcticFjord => "arctic-fjord",
            ThemeId::GildedLedger => "gilded-ledger",
            ThemeId::CottonPress => "cotton-press",
            ThemeId::RoseQuartz => "rose-quartz",
            ThemeId::KilnClay => "kiln-clay",
        }
    }

    /// Signature generative backdrop motif for this theme.
    pub const fn motif(self) -> CanvasMotif {
        match self {
            ThemeId::MidnightBeacon | ThemeId::CottonPress => CanvasMotif::BeaconFresnel,
            ThemeId::TitaniumBlack => CanvasMotif::TopographicContours,
            ThemeId::ArcticFjord => CanvasMotif::IsometricDraft,
            ThemeId::WalnutBrass | ThemeId::RoseQuartz => CanvasMotif::GoldenRatioPlate,
            ThemeId::GildedLedger | ThemeId::WoodcutParchment => CanvasMotif::WoodcutPress,
            ThemeId::KilnClay => CanvasMotif::AcousticSchematic,
            ThemeId::KanagawaWave => CanvasMotif::SeigaihaWaves,
            ThemeId::RosePine | ThemeId::RoseDawn => CanvasMotif::CymaticIsobars,
            ThemeId::MochaVelvet => CanvasMotif::HarmonicConstellation,
            ThemeId::PrismTrip => CanvasMotif::LiquidLightShow,
            ThemeId::FlexokiPaper => CanvasMotif::InkyVellumDots,
            ThemeId::AtelierObsidian
            | ThemeId::AtelierCobalt
            | ThemeId::AtelierSpruce
            | ThemeId::ArchivalVellum
            | ThemeId::LinenPress
            | ThemeId::LimestoneStudio
            | ThemeId::ClassicBlueprint
            | ThemeId::BlueprintPaper
            | ThemeId::CadSlate
            | ThemeId::CadPaper
            | ThemeId::GraphiteDesk
            | ThemeId::VellumGraph => CanvasMotif::DraftingGrid,
            _ => CanvasMotif::None,
        }
    }

    /// Physical surface material texture for the 8 blind-calibrated studio themes.
    pub const fn material(self) -> MaterialTexture {
        match self {
            ThemeId::MidnightBeacon | ThemeId::GildedLedger => MaterialTexture::CopperplateStipple,
            ThemeId::TitaniumBlack | ThemeId::ArcticFjord | ThemeId::CottonPress => {
                MaterialTexture::BrushedMetal
            }
            ThemeId::WalnutBrass | ThemeId::RoseQuartz => MaterialTexture::WoodLeather,
            ThemeId::KilnClay => MaterialTexture::VellumFiber,
            _ => MaterialTexture::None,
        }
    }

    /// True for signature motif themes that paint custom contour/wave/liquid-light canvas art.
    pub const fn is_sculpted(self) -> bool {
        !matches!(self.motif(), CanvasMotif::None | CanvasMotif::DraftingGrid)
    }

    /// True for the 8 curated Tactile 3D Studio themes calibrated from blind A/B testing.
    pub const fn is_tactile_3d(self) -> bool {
        matches!(
            self,
            ThemeId::MidnightBeacon
                | ThemeId::TitaniumBlack
                | ThemeId::ArcticFjord
                | ThemeId::WalnutBrass
                | ThemeId::GildedLedger
                | ThemeId::RoseQuartz
                | ThemeId::CottonPress
                | ThemeId::KilnClay
        )
    }

    /// True for Textured Studio themes that add tactile procedural micro-grain, signature motifs,
    /// dual-layer card shadows, and a theme-synced Lantern overlay.
    pub const fn is_textured(self) -> bool {
        matches!(
            self,
            ThemeId::AtelierObsidian
                | ThemeId::AtelierCobalt
                | ThemeId::AtelierSpruce
                | ThemeId::ArchivalVellum
                | ThemeId::LinenPress
                | ThemeId::LimestoneStudio
                | ThemeId::MidnightBeacon
                | ThemeId::WoodcutParchment
                | ThemeId::KanagawaWave
                | ThemeId::RosePine
                | ThemeId::MochaVelvet
                | ThemeId::PrismTrip
                | ThemeId::FlexokiPaper
                | ThemeId::RoseDawn
                | ThemeId::TitaniumBlack
                | ThemeId::ArcticFjord
                | ThemeId::WalnutBrass
                | ThemeId::GildedLedger
                | ThemeId::RoseQuartz
                | ThemeId::CottonPress
                | ThemeId::KilnClay
        )
    }

    /// Optional subtle backdrop tint `(base_rgb, minor_weight_255, major_weight_255)` for
    /// blueprint / textured themes (`None` on legacy solid-canvas themes). Weights are sRGB blend
    /// ratios out of `255` against `p.bg` so GPU alpha compositing never inflates dark line brightness.
    pub fn grid_style(self) -> Option<(Color32, u8, u8)> {
        match self {
            ThemeId::ClassicBlueprint => Some((hex(0x93c5fd), 8, 17)),
            ThemeId::BlueprintPaper => Some((hex(0x1d5cd6), 9, 19)),
            ThemeId::CadSlate => Some((hex(0x38bdf8), 8, 16)),
            ThemeId::CadPaper => Some((hex(0x0369a1), 9, 19)),
            ThemeId::GraphiteDesk => Some((hex(0xffffff), 7, 15)),
            ThemeId::VellumGraph => Some((hex(0x0e7490), 10, 21)),
            ThemeId::AtelierObsidian => Some((hex(0xf4e3d0), 7, 16)),
            ThemeId::AtelierCobalt => Some((hex(0x93c5fd), 8, 19)),
            ThemeId::AtelierSpruce => Some((hex(0xa7d7c5), 7, 16)),
            ThemeId::ArchivalVellum => Some((hex(0x155475), 9, 20)),
            ThemeId::LinenPress => Some((hex(0x9a3a1e), 8, 18)),
            ThemeId::LimestoneStudio => Some((hex(0x145d63), 8, 18)),
            // Dark 4: Balanced Studio prominence (1610.2 Elo, 27W-4L in blind A/B testing)
            ThemeId::MidnightBeacon => Some((hex(0xe8ad45), 24, 50)),
            ThemeId::TitaniumBlack => Some((hex(0x58a6ff), 24, 50)),
            ThemeId::ArcticFjord => Some((hex(0x5ce1e6), 22, 46)),
            ThemeId::WalnutBrass => Some((hex(0xe69b56), 24, 50)),
            // Light 4: Subtle Watermark prominence (1545.2 Elo, 12W-6L in blind A/B testing)
            ThemeId::GildedLedger => Some((hex(0x6e440c), 14, 30)),
            ThemeId::RoseQuartz => Some((hex(0x7c1d43), 13, 28)),
            ThemeId::CottonPress => Some((hex(0x844734), 14, 30)),
            ThemeId::KilnClay => Some((hex(0x883314), 13, 28)),
            ThemeId::WoodcutParchment => Some((hex(0x756450), 13, 28)),
            ThemeId::KanagawaWave => Some((hex(0xe6c384), 11, 24)),
            ThemeId::RosePine => Some((hex(0xebbcba), 11, 24)),
            ThemeId::MochaVelvet => Some((hex(0xcba6f7), 11, 24)),
            ThemeId::PrismTrip => Some((hex(0xd8c394), 10, 22)),
            ThemeId::FlexokiPaper => Some((hex(0x1a569c), 12, 26)),
            ThemeId::RoseDawn => Some((hex(0x9c3d59), 11, 24)),
            _ => None,
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase();
        if s == "gilded-harbor" || s == "gilded harbor" {
            return Some(ThemeId::WoodcutParchment);
        }
        Self::ALL.into_iter().find(|t| t.key() == s || t.label().to_ascii_lowercase() == s)
    }

    pub fn next(self) -> Self {
        match Self::CURATED.iter().position(|t| *t == self) {
            Some(i) => Self::CURATED[(i + 1) % Self::CURATED.len()],
            None => Self::CURATED[0],
        }
    }

    pub fn palette(self) -> Palette {
        let grid = self.grid_style();
        let textured = self.is_textured();
        let tactile_3d = self.is_tactile_3d();
        let motif = self.motif();
        let material = self.material();
        match self {
            ThemeId::ClassicBlueprint => Palette {
                dark: true,
                bg: hex(0x0a1526),
                surface: hex(0x0f1e36),
                surface2: hex(0x162b4d),
                nav: hex(0x08101e),
                line: hex(0x6283ae),
                fg: hex(0xf2f6fc),
                muted: hex(0xb6cbe8),
                faint: hex(0x9bb6db),
                accent: hex(0x52a5ff),
                accent_fg: hex(0x061326),
                rec: hex(0xff8088),
                amber: hex(0xf5b249),
                green: hex(0x4ade80),
                blue: hex(0x74b9ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::BlueprintPaper => Palette {
                dark: false,
                bg: hex(0xf5f8fc),
                surface: hex(0xffffff),
                surface2: hex(0xe8f0fa),
                nav: hex(0xecf2fa),
                line: hex(0x647c9b),
                fg: hex(0x0b192c),
                muted: hex(0x3a506e),
                faint: hex(0x4c6382),
                accent: hex(0x1d5cd6),
                accent_fg: hex(0xffffff),
                rec: hex(0xc42b37),
                amber: hex(0x9e5800),
                green: hex(0x16794b),
                blue: hex(0x1d5cd6),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::CadSlate => Palette {
                dark: true,
                bg: hex(0x0e131a),
                surface: hex(0x151c26),
                surface2: hex(0x1e2836),
                nav: hex(0x0a0e14),
                line: hex(0x60768d),
                fg: hex(0xf0f6fc),
                muted: hex(0xb0c2d6),
                faint: hex(0x93a9c0),
                accent: hex(0x38bdf8),
                accent_fg: hex(0x071824),
                rec: hex(0xff828b),
                amber: hex(0xf4b342),
                green: hex(0x4ade80),
                blue: hex(0x60b5ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::CadPaper => Palette {
                dark: false,
                bg: hex(0xf6f9fc),
                surface: hex(0xffffff),
                surface2: hex(0xe7f1f8),
                nav: hex(0xecf3f9),
                line: hex(0x627b8e),
                fg: hex(0x0d1924),
                muted: hex(0x395163),
                faint: hex(0x4b6478),
                accent: hex(0x0369a1),
                accent_fg: hex(0xffffff),
                rec: hex(0xc42b37),
                amber: hex(0x9a5700),
                green: hex(0x157a4b),
                blue: hex(0x0369a1),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::GraphiteDesk => Palette {
                dark: true,
                bg: hex(0x151618),
                surface: hex(0x1e2024),
                surface2: hex(0x282b31),
                nav: hex(0x101113),
                line: hex(0x69717d),
                fg: hex(0xf3f4f6),
                muted: hex(0xb6bcc6),
                faint: hex(0x99a1ae),
                accent: hex(0xf4833b),
                accent_fg: hex(0x1c0d03),
                rec: hex(0xff8589),
                amber: hex(0xf5b249),
                green: hex(0x4ade80),
                blue: hex(0x6ea8fe),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::VellumGraph => Palette {
                dark: false,
                bg: hex(0xf7f3e8),
                surface: hex(0xfffdf8),
                surface2: hex(0xede6d5),
                nav: hex(0xf0eadb),
                line: hex(0x766d61),
                fg: hex(0x1f1c18),
                muted: hex(0x524b42),
                faint: hex(0x635b51),
                accent: hex(0xb84312),
                accent_fg: hex(0xffffff),
                rec: hex(0xbd2c36),
                amber: hex(0x935300),
                green: hex(0x17784a),
                blue: hex(0x1d5e96),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            // Values taken from the original app.css (:root) — see MECHANICS.md.
            ThemeId::WarmCharcoal => Palette {
                dark: true,
                bg: hex(0x211f1d),
                surface: hex(0x2d2925),
                surface2: hex(0x3b342d),
                nav: hex(0x1b1a18),
                line: hex(0xa49380),
                fg: hex(0xf1e9dd),
                muted: hex(0xc8bdaf),
                faint: hex(0xb9ab9b),
                accent: hex(0xdcc09a),
                accent_fg: hex(0x282117),
                rec: hex(0xff8589),
                amber: hex(0xf5a524),
                green: hex(0x4ade80),
                blue: hex(0x5b8cff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Paper => Palette {
                dark: false,
                bg: hex(0xf6f1e9),
                surface: hex(0xfffdf9),
                surface2: hex(0xefe7db),
                nav: hex(0xebe3d5),
                line: hex(0xbfae98),
                fg: hex(0x2a241d),
                muted: hex(0x5b5044),
                faint: hex(0x736657),
                accent: hex(0x8f6128),
                accent_fg: hex(0xfffaf2),
                rec: hex(0xb82d44),
                amber: hex(0x8a5508),
                green: hex(0x247240),
                blue: hex(0x3a6ee8),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Midnight => Palette {
                dark: true,
                bg: hex(0x0f1420),
                surface: hex(0x172033),
                surface2: hex(0x22304a),
                nav: hex(0x0b0f18),
                line: hex(0x4a5f86),
                fg: hex(0xe6edf7),
                muted: hex(0xa3b1c6),
                faint: hex(0x8c9ab0),
                accent: hex(0x7aa7ff),
                accent_fg: hex(0x0b1220),
                rec: hex(0xff7a8a),
                amber: hex(0xf5b041),
                green: hex(0x4ade80),
                blue: hex(0x5b8cff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Sage => Palette {
                dark: true,
                bg: hex(0x1c211e),
                surface: hex(0x252c28),
                surface2: hex(0x313a34),
                nav: hex(0x161a18),
                line: hex(0x7f9686),
                fg: hex(0xe8efe9),
                muted: hex(0xb5c4b9),
                faint: hex(0x95a69a),
                accent: hex(0x9fd3a8),
                accent_fg: hex(0x142017),
                rec: hex(0xff8a8a),
                amber: hex(0xf2b84b),
                green: hex(0x6ee7a0),
                blue: hex(0x6aa0ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::HighContrast => Palette {
                dark: true,
                bg: hex(0x000000),
                surface: hex(0x0c0c0c),
                surface2: hex(0x1f1f1f),
                nav: hex(0x000000),
                line: hex(0xffffff),
                fg: hex(0xffffff),
                muted: hex(0xe6e6e6),
                faint: hex(0xc8c8c8),
                accent: hex(0xffd400),
                accent_fg: hex(0x000000),
                rec: hex(0xff5c5c),
                amber: hex(0xffb000),
                green: hex(0x3cff7a),
                blue: hex(0x5b8cff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Espresso => Palette {
                dark: true,
                bg: hex(0x1b1412),
                surface: hex(0x281e1b),
                surface2: hex(0x372a25),
                nav: hex(0x140f0d),
                line: hex(0x8a7263),
                fg: hex(0xf6ece4),
                muted: hex(0xcab8ab),
                faint: hex(0xaa9687),
                accent: hex(0xe88d5a),
                accent_fg: hex(0x1a100b),
                rec: hex(0xff837b),
                amber: hex(0xf4b342),
                green: hex(0x62d98b),
                blue: hex(0x7aa8ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Nordic => Palette {
                dark: true,
                bg: hex(0x161b22),
                surface: hex(0x1f2733),
                surface2: hex(0x2a3545),
                nav: hex(0x10151b),
                line: hex(0x75889f),
                fg: hex(0xedf3fa),
                muted: hex(0xb0c0d4),
                faint: hex(0x90a3ba),
                accent: hex(0x76c7d8),
                accent_fg: hex(0x0b1a20),
                rec: hex(0xff7d8a),
                amber: hex(0xf0be59),
                green: hex(0x6bdba0),
                blue: hex(0x78b0ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Plum => Palette {
                dark: true,
                bg: hex(0x1c1624),
                surface: hex(0x271f33),
                surface2: hex(0x352b44),
                nav: hex(0x14101b),
                line: hex(0x85749a),
                fg: hex(0xf4eef9),
                muted: hex(0xc5b7d4),
                faint: hex(0xa594b8),
                accent: hex(0xd7a4ea),
                accent_fg: hex(0x1f1229),
                rec: hex(0xff829c),
                amber: hex(0xf4bc56),
                green: hex(0x6ce0a4),
                blue: hex(0x86b3ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Ocean => Palette {
                dark: true,
                bg: hex(0x0e1d21),
                surface: hex(0x152a30),
                surface2: hex(0x1f3b43),
                nav: hex(0x091518),
                line: hex(0x6f9299),
                fg: hex(0xeaf6f7),
                muted: hex(0xa6c4c9),
                faint: hex(0x88aab0),
                accent: hex(0x5dd6c7),
                accent_fg: hex(0x071d1b),
                rec: hex(0xff8282),
                amber: hex(0xf5ba52),
                green: hex(0x64e09e),
                blue: hex(0x73b6ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Obsidian => Palette {
                dark: true,
                bg: hex(0x0b0c0e),
                surface: hex(0x15171c),
                surface2: hex(0x21242c),
                nav: hex(0x07080a),
                line: hex(0x6c7382),
                fg: hex(0xf4f5f7),
                muted: hex(0xb6bcc8),
                faint: hex(0x939aa8),
                accent: hex(0xf5a058),
                accent_fg: hex(0x1a0e05),
                rec: hex(0xff7882),
                amber: hex(0xf6b942),
                green: hex(0x56df8c),
                blue: hex(0x6ea4ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Mist => Palette {
                dark: false,
                bg: hex(0xf2f5f9),
                surface: hex(0xffffff),
                surface2: hex(0xe5ecf4),
                nav: hex(0xe8eef5),
                line: hex(0x7a8b9f),
                fg: hex(0x18212f),
                muted: hex(0x475569),
                faint: hex(0x5c6b7f),
                accent: hex(0x2b5bc7),
                accent_fg: hex(0xffffff),
                rec: hex(0xc0263f),
                amber: hex(0x8f5600),
                green: hex(0x1a7244),
                blue: hex(0x2557c2),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::Blossom => Palette {
                dark: false,
                bg: hex(0xfaf2f2),
                surface: hex(0xfffdfd),
                surface2: hex(0xf2e3e5),
                nav: hex(0xf4e7e8),
                line: hex(0x957a82),
                fg: hex(0x2a1c22),
                muted: hex(0x5e4750),
                faint: hex(0x735963),
                accent: hex(0x9e3356),
                accent_fg: hex(0xfffafb),
                rec: hex(0xb82442),
                amber: hex(0x8a5108),
                green: hex(0x226e44),
                blue: hex(0x325ec4),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::AtelierObsidian => Palette {
                dark: true,
                bg: hex(0x12151b),
                surface: hex(0x1b2029),
                surface2: hex(0x252c38),
                nav: hex(0x0c0e12),
                line: hex(0x697994),
                fg: hex(0xf4f6fa),
                muted: hex(0xbac5d6),
                faint: hex(0x9caac0),
                accent: hex(0xea9247),
                accent_fg: hex(0x180d04),
                rec: hex(0xff8288),
                amber: hex(0xf5b249),
                green: hex(0x4ade80),
                blue: hex(0x6ea8fe),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::AtelierCobalt => Palette {
                dark: true,
                bg: hex(0x08111f),
                surface: hex(0x11223b),
                surface2: hex(0x1b3356),
                nav: hex(0x050b14),
                line: hex(0x6287b8),
                fg: hex(0xf3f7fd),
                muted: hex(0xb8cde9),
                faint: hex(0x9ab6db),
                accent: hex(0x5daeff),
                accent_fg: hex(0x051326),
                rec: hex(0xff828a),
                amber: hex(0xf5b249),
                green: hex(0x4ade80),
                blue: hex(0x74b9ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::AtelierSpruce => Palette {
                dark: true,
                bg: hex(0x0d1513),
                surface: hex(0x15221f),
                surface2: hex(0x1e302c),
                nav: hex(0x080e0d),
                line: hex(0x5e7d75),
                fg: hex(0xf1f7f5),
                muted: hex(0xb6cbc5),
                faint: hex(0x95b0a8),
                accent: hex(0xdfb05c),
                accent_fg: hex(0x181103),
                rec: hex(0xff8489),
                amber: hex(0xf5b64d),
                green: hex(0x52e088),
                blue: hex(0x6db2ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::ArchivalVellum => Palette {
                dark: false,
                bg: hex(0xeee8da),
                surface: hex(0xfdfaf3),
                surface2: hex(0xe2d9c5),
                nav: hex(0xe4dcc9),
                line: hex(0x73695a),
                fg: hex(0x1a1815),
                muted: hex(0x4a433a),
                faint: hex(0x5c5348),
                accent: hex(0x155475),
                accent_fg: hex(0xffffff),
                rec: hex(0xb52934),
                amber: hex(0x8c4f00),
                green: hex(0x156f44),
                blue: hex(0x1a568d),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::LinenPress => Palette {
                dark: false,
                bg: hex(0xede5dc),
                surface: hex(0xfcf8f3),
                surface2: hex(0xe1d6c9),
                nav: hex(0xe3d8cb),
                line: hex(0x74665b),
                fg: hex(0x1d1714),
                muted: hex(0x4e4139),
                faint: hex(0x605147),
                accent: hex(0x9a3a1e),
                accent_fg: hex(0xffffff),
                rec: hex(0xb02732),
                amber: hex(0x8a4d00),
                green: hex(0x176d43),
                blue: hex(0x1b568c),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::LimestoneStudio => Palette {
                dark: false,
                bg: hex(0xe5e8ea),
                surface: hex(0xf6f8f9),
                surface2: hex(0xd6dcdf),
                nav: hex(0xd9dfe2),
                line: hex(0x626c74),
                fg: hex(0x151a1e),
                muted: hex(0x3f4950),
                faint: hex(0x505b63),
                accent: hex(0x145d63),
                accent_fg: hex(0xffffff),
                rec: hex(0xae2733),
                amber: hex(0x884c00),
                green: hex(0x156b42),
                blue: hex(0x19548a),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::MidnightBeacon => Palette {
                dark: true,
                bg: hex(0x0a1320),
                surface: hex(0x111f35),
                surface2: hex(0x192d4b),
                nav: hex(0x060c15),
                line: hex(0x5f7ea8),
                fg: hex(0xf5efe2),
                muted: hex(0xc3d0e0),
                faint: hex(0xa3b6cd),
                accent: hex(0xe8ad45),
                accent_fg: hex(0x160f03),
                rec: hex(0xff858d),
                amber: hex(0xf4b649),
                green: hex(0x4ee089),
                blue: hex(0x6eb3ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::WoodcutParchment => Palette {
                dark: false,
                bg: hex(0xefe6d2),
                surface: hex(0xfaf5e8),
                surface2: hex(0xe3d6bc),
                nav: hex(0xe5d9c0),
                line: hex(0x756450),
                fg: hex(0x1c150f),
                muted: hex(0x4a3b2c),
                faint: hex(0x5c4a38),
                accent: hex(0x933017),
                accent_fg: hex(0xffffff),
                rec: hex(0xb02732),
                amber: hex(0x884c00),
                green: hex(0x176b41),
                blue: hex(0x1b548a),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::KanagawaWave => Palette {
                dark: true,
                bg: hex(0x16161d),
                surface: hex(0x1f1f28),
                surface2: hex(0x2a2a37),
                nav: hex(0x101016),
                line: hex(0x6d6d88),
                fg: hex(0xf2ecbc),
                muted: hex(0xc8c093),
                faint: hex(0xa8a384),
                accent: hex(0xe6c384),
                accent_fg: hex(0x181308),
                rec: hex(0xff808b),
                amber: hex(0xffb454),
                green: hex(0x76d98a),
                blue: hex(0x7fb4ca),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::RosePine => Palette {
                dark: true,
                bg: hex(0x191724),
                surface: hex(0x1f1d2e),
                surface2: hex(0x26233a),
                nav: hex(0x12101b),
                line: hex(0x6e6a86),
                fg: hex(0xf2effc),
                muted: hex(0xc4bedb),
                faint: hex(0xa69fc2),
                accent: hex(0xebbcba),
                accent_fg: hex(0x1c1214),
                rec: hex(0xf6829c),
                amber: hex(0xf6c177),
                green: hex(0x67d9a8),
                blue: hex(0x9ccfd8),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::MochaVelvet => Palette {
                dark: true,
                bg: hex(0x141420),
                surface: hex(0x1e1e2e),
                surface2: hex(0x2b2c40),
                nav: hex(0x0e0e17),
                line: hex(0x6c7086),
                fg: hex(0xf2f5ff),
                muted: hex(0xc3cbe3),
                faint: hex(0xa6adc8),
                accent: hex(0xcba6f7),
                accent_fg: hex(0x160e24),
                rec: hex(0xf38ba8),
                amber: hex(0xfab387),
                green: hex(0xa6e3a1),
                blue: hex(0x89b4fa),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::PrismTrip => Palette {
                dark: true,
                bg: hex(0x10131a),
                surface: hex(0x171b24),
                surface2: hex(0x202633),
                nav: hex(0x0b0d12),
                line: hex(0x677186),
                fg: hex(0xf3efe4),
                muted: hex(0xc5bfb0),
                faint: hex(0x9f998a),
                accent: hex(0xe2a44c),
                accent_fg: hex(0x181004),
                rec: hex(0xf07d78),
                amber: hex(0xf2b44b),
                green: hex(0x5bd9a4),
                blue: hex(0x7ab8eb),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::FlexokiPaper => Palette {
                dark: false,
                bg: hex(0xf2f0e5),
                surface: hex(0xfffcf0),
                surface2: hex(0xe6e2d3),
                nav: hex(0xe8e5d8),
                line: hex(0x6f6b60),
                fg: hex(0x100f0f),
                muted: hex(0x403e39),
                faint: hex(0x57544d),
                accent: hex(0x1a569c),
                accent_fg: hex(0xffffff),
                rec: hex(0xaf2530),
                amber: hex(0x8a4d00),
                green: hex(0x186b40),
                blue: hex(0x1a569c),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::RoseDawn => Palette {
                dark: false,
                bg: hex(0xfaf4ed),
                surface: hex(0xfffaf3),
                surface2: hex(0xf0e6dc),
                nav: hex(0xf2e9e1),
                line: hex(0x797082),
                fg: hex(0x231e33),
                muted: hex(0x4b4563),
                faint: hex(0x5d5778),
                accent: hex(0x8c2e4b),
                accent_fg: hex(0xffffff),
                rec: hex(0xb42947),
                amber: hex(0x8c4e08),
                green: hex(0x1b6d48),
                blue: hex(0x235b78),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::TitaniumBlack => Palette {
                dark: true,
                bg: hex(0x0d0f13),
                surface: hex(0x151921),
                surface2: hex(0x1f2530),
                nav: hex(0x080a0d),
                line: hex(0x687387),
                fg: hex(0xf4f6fa),
                muted: hex(0xbcc5d4),
                faint: hex(0x9aa6ba),
                accent: hex(0x58a6ff),
                accent_fg: hex(0x051326),
                rec: hex(0xff8088),
                amber: hex(0xf5b449),
                green: hex(0x4ee089),
                blue: hex(0x70b5ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::WalnutBrass => Palette {
                dark: true,
                bg: hex(0x14100e),
                surface: hex(0x1e1815),
                surface2: hex(0x2b221d),
                nav: hex(0x0c0908),
                line: hex(0x826f63),
                fg: hex(0xf7efe6),
                muted: hex(0xcfc0b4),
                faint: hex(0xafa093),
                accent: hex(0xe69b56),
                accent_fg: hex(0x1a0f05),
                rec: hex(0xff8580),
                amber: hex(0xf4b64d),
                green: hex(0x5ce08e),
                blue: hex(0x7ab0ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::ArcticFjord => Palette {
                dark: true,
                bg: hex(0x09151b),
                surface: hex(0x10222b),
                surface2: hex(0x183340),
                nav: hex(0x050d11),
                line: hex(0x5c889c),
                fg: hex(0xeef7fa),
                muted: hex(0xb4cdd6),
                faint: hex(0x96b5c2),
                accent: hex(0x5ce1e6),
                accent_fg: hex(0x041a1c),
                rec: hex(0xff828c),
                amber: hex(0xf5b64c),
                green: hex(0x52e290),
                blue: hex(0x6eb8ff),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::GildedLedger => Palette {
                dark: false,
                bg: hex(0xf3ecdc),
                surface: hex(0xfffcf4),
                surface2: hex(0xe6dcc5),
                nav: hex(0xeae1cc),
                line: hex(0x736854),
                fg: hex(0x1d1810),
                muted: hex(0x4d4232),
                faint: hex(0x5e513e),
                accent: hex(0x6e440c),
                accent_fg: hex(0xffffff),
                rec: hex(0xb32631),
                amber: hex(0x864c00),
                green: hex(0x166b41),
                blue: hex(0x1a548c),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::CottonPress => Palette {
                dark: false,
                bg: hex(0xf1ebe0),
                surface: hex(0xfcf9f2),
                surface2: hex(0xe4dccd),
                nav: hex(0xe7dfd1),
                line: hex(0x746759),
                fg: hex(0x1a1512),
                muted: hex(0x4b3f36),
                faint: hex(0x5d4f45),
                accent: hex(0x942c15),
                accent_fg: hex(0xffffff),
                rec: hex(0xb32631),
                amber: hex(0x8c4e00),
                green: hex(0x166d42),
                blue: hex(0x1a568e),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::RoseQuartz => Palette {
                dark: false,
                bg: hex(0xf5ecee),
                surface: hex(0xfffafb),
                surface2: hex(0xe9dce0),
                nav: hex(0xede0e4),
                line: hex(0x78646c),
                fg: hex(0x21151a),
                muted: hex(0x523b45),
                faint: hex(0x634955),
                accent: hex(0x7c1d43),
                accent_fg: hex(0xffffff),
                rec: hex(0xb0223d),
                amber: hex(0x8a4d00),
                green: hex(0x166b42),
                blue: hex(0x1c538a),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
            ThemeId::KilnClay => Palette {
                dark: false,
                bg: hex(0xefe6dd),
                surface: hex(0xfcf8f4),
                surface2: hex(0xe2d5c9),
                nav: hex(0xe6dace),
                line: hex(0x74655a),
                fg: hex(0x1d1612),
                muted: hex(0x4f4037),
                faint: hex(0x5f4e44),
                accent: hex(0x883314),
                accent_fg: hex(0xffffff),
                rec: hex(0xb02633),
                amber: hex(0x874b00),
                green: hex(0x166b41),
                blue: hex(0x1a548a),
                grid,
                textured,
                tactile_3d,
                motif,
                material,
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum LayoutId {
    /// Top rail with page tabs, like the original "Writer's Desk".
    /// Accepts legacy saved `"Focus"` values so existing settings files migrate cleanly.
    #[serde(alias = "Focus")]
    Desk,
    /// Collapsible icon ↔ label navigation rail on the left (new default for fresh installs).
    #[default]
    Sidebar,
    /// Small single-column window.
    Compact,
}

impl LayoutId {
    pub const ALL: [LayoutId; 3] = [LayoutId::Desk, LayoutId::Sidebar, LayoutId::Compact];

    pub fn label(self) -> &'static str {
        match self {
            LayoutId::Desk => "Writer's desk",
            LayoutId::Sidebar => "Sidebar",
            LayoutId::Compact => "Compact",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            LayoutId::Desk => "Tabs along the top",
            LayoutId::Sidebar => "Pages on the left",
            LayoutId::Compact => "Small, one column",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            LayoutId::Desk => "desk",
            LayoutId::Sidebar => "sidebar",
            LayoutId::Compact => "compact",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        let s = s.to_ascii_lowercase();
        Self::ALL.into_iter().find(|l| l.key() == s)
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// Minimum inner viewport size `(width, height)` in logical points required by this layout
    /// so its navigation chrome and primary content columns never clip or crowd.
    pub fn min_inner_size(self) -> [f32; 2] {
        match self {
            LayoutId::Desk => [760.0, 560.0],
            LayoutId::Sidebar => [820.0, 560.0],
            LayoutId::Compact => [480.0, 560.0],
        }
    }

    /// Default inner viewport size `(width, height)` in logical points when launching or
    /// switching into this layout.
    pub fn default_inner_size(self) -> [f32; 2] {
        match self {
            LayoutId::Desk => [920.0, 720.0],
            LayoutId::Sidebar => [960.0, 720.0],
            LayoutId::Compact => [480.0, 760.0],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub nav: Color32,
    pub line: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_fg: Color32,
    pub rec: Color32,
    pub amber: Color32,
    pub green: Color32,
    #[allow(dead_code)]
    pub blue: Color32,
    pub grid: Option<(Color32, u8, u8)>,
    pub textured: bool,
    pub tactile_3d: bool,
    pub motif: CanvasMotif,
    pub material: MaterialTexture,
}

impl Palette {
    pub fn accent_soft(&self) -> Color32 {
        let [r, g, b, _] = self.accent.to_array();
        Color32::from_rgba_unmultiplied(r, g, b, 38)
    }
    pub fn line_soft(&self) -> Color32 {
        blend(self.surface, self.line, 0.45)
    }
    pub fn line_faint(&self) -> Color32 {
        blend(self.bg, self.line, 0.25)
    }

    /// Blind-calibrated card layering on the 8 Tactile 3D Studio themes:
    /// 84% smoked glass (`214/255`) on Dark themes (1619.4 Elo) and 92% frosted vellum (`235/255`)
    /// on Light themes (1547.9 Elo), preserving >= 14:1 AAA body text contrast.
    pub fn card_fill(&self) -> Color32 {
        if self.tactile_3d {
            let a = if self.dark { 214 } else { 235 };
            Color32::from_rgba_unmultiplied(self.surface.r(), self.surface.g(), self.surface.b(), a)
        } else if self.grid.is_some() {
            let a = if self.dark { 206 } else { 212 };
            Color32::from_rgba_unmultiplied(self.surface.r(), self.surface.g(), self.surface.b(), a)
        } else {
            self.surface
        }
    }

    /// Hero recording deck fill matching Dark smoked glass (`210/255`) and Light frosted vellum (`232/255`).
    pub fn hero_fill(&self) -> Color32 {
        if self.tactile_3d {
            let base = if self.dark {
                blend(self.surface, Color32::WHITE, 0.025)
            } else {
                self.surface
            };
            let a = if self.dark { 210 } else { 232 };
            Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), a)
        } else if self.grid.is_some() {
            let a = if self.dark { 194 } else { 204 };
            Color32::from_rgba_unmultiplied(self.surface.r(), self.surface.g(), self.surface.b(), a)
        } else {
            self.surface
        }
    }

    /// Effective opaque background behind text inside cards, matching alpha compositing over `self.bg`.
    pub fn card_composite_bg(&self) -> Color32 {
        if self.tactile_3d {
            let t = if self.dark { 214.0 / 255.0 } else { 235.0 / 255.0 };
            blend(self.bg, self.surface, t)
        } else if self.grid.is_some() {
            let t = if self.dark { 206.0 / 255.0 } else { 212.0 / 255.0 };
            blend(self.bg, self.surface, t)
        } else {
            self.surface
        }
    }

    /// Quantile intensity color (`level` in `0..=4`) for the Insights activity heatmap,
    /// interpolating cleanly from `self.surface2` (0) to `self.accent` (4).
    #[allow(dead_code)]
    pub fn heatmap_color(&self, level: u8) -> Color32 {
        let t = match level {
            0 => 0.0,
            1 => 0.28,
            2 => 0.52,
            3 => 0.76,
            _ => 1.0,
        };
        blend(self.surface2, self.accent, t)
    }

    /// High-contrast ring color marking today's cell on the Insights activity heatmap.
    #[allow(dead_code)]
    pub fn heatmap_today_ring(&self) -> Color32 {
        self.fg
    }

    /// Nudge `cand` toward `fg` until WCAG AA (`>= 4.6:1`) holds against `bg`.
    pub(crate) fn ensure_text_aa(cand: Color32, bg: Color32, fg: Color32) -> Color32 {
        if contrast_ratio(cand, bg) >= 4.6 {
            return cand;
        }
        for step in 1..=20 {
            let c = blend(cand, fg, step as f32 * 0.05);
            if contrast_ratio(c, bg) >= 4.6 {
                return c;
            }
        }
        fg
    }

    /// WCAG-AA (`>= 4.5:1`) `(fg, fill)` pair for `widgets::danger_btn`.
    pub fn danger_btn_colors(&self) -> (Color32, Color32) {
        let fill = blend(self.surface, self.rec, 0.16);
        let fg = Self::ensure_text_aa(self.rec, fill, self.fg);
        (fg, fill)
    }

    /// WCAG-AA (`>= 4.5:1`) `(count_fg, row_fill)` pair for History jump-rail counts.
    pub fn jump_rail_count_colors(&self, active: bool) -> (Color32, Color32) {
        let fill = if active {
            blend(self.surface, self.accent, 0.16)
        } else {
            self.surface
        };
        let cand = if active { self.muted } else { self.faint };
        let fg = Self::ensure_text_aa(cand, fill, self.fg);
        (fg, fill)
    }

    /// Subtle stroke for upcoming days in the final Sunday–Saturday week of the heatmap.
    #[allow(dead_code)]
    pub fn heatmap_future_stroke(&self) -> Color32 {
        blend(self.card_composite_bg(), self.line, 0.35)
    }

    /// WCAG-AA UI-contrast (`>= 3.0:1`) folder badge dot color for slots `0..=4`.
    #[allow(dead_code)]
    pub fn folder_dot(&self, slot: u8) -> Color32 {
        let base = match slot % 5 {
            0 => self.accent,
            1 => self.blue,
            2 => self.green,
            3 => self.amber,
            _ => self.rec,
        };
        let card_bg = self.card_composite_bg();
        if contrast_ratio(base, card_bg) >= 3.0 && contrast_ratio(base, self.nav) >= 3.0 {
            return base;
        }
        for step in 1..=20 {
            let cand = blend(base, self.fg, step as f32 * 0.05);
            if contrast_ratio(cand, card_bg) >= 3.1 && contrast_ratio(cand, self.nav) >= 3.1 {
                return cand;
            }
        }
        self.fg
    }

    /// Dark translucent cutout scrim painted around Spotlight tour targets.
    pub fn spotlight_scrim(&self) -> Color32 {
        Color32::from_black_alpha(if self.dark { 176 } else { 156 })
    }

    /// Opaque subtle accent-tinted surface fill for dismissible Info Banner cards,
    /// preserving `>= 4.5:1` contrast with `self.fg` and `self.muted` across all 18 themes.
    pub fn info_banner_fill(&self) -> Color32 {
        blend(self.surface, self.accent, if self.dark { 0.11 } else { 0.08 })
    }

    /// Active navigation row/tile fill inside the collapsible left sidebar rail.
    pub fn sidebar_active_fill(&self) -> Color32 {
        blend(self.nav, self.accent, if self.dark { 0.16 } else { 0.11 })
    }

    /// Floating Spotlight tour callout card background.
    pub fn tour_callout_fill(&self) -> Color32 {
        self.surface
    }

    /// Opaque muted fill for disabled buttons (avoids `egui`'s hardcoded alpha dimming).
    pub fn disabled_btn_fill(&self) -> Color32 {
        blend(self.surface, self.surface2, 0.45)
    }

    /// Foreground color for disabled buttons, guaranteed `>= 4.5:1` contrast against
    /// `disabled_btn_fill()`, `surface`, and `card_composite_bg()` across all 18 themes.
    pub fn disabled_btn_fg(&self) -> Color32 {
        let fill = self.disabled_btn_fill();
        let comp = self.card_composite_bg();
        for cand in [self.faint, self.muted, self.fg] {
            if contrast_ratio(cand, fill) >= 4.5
                && contrast_ratio(cand, self.surface) >= 4.5
                && contrast_ratio(cand, comp) >= 4.5
            {
                return cand;
            }
        }
        self.fg
    }

    /// Foreground color for glyphs drawn atop `self.rec`, preserving `>= 4.5:1` contrast.
    pub fn rec_fg(&self) -> Color32 {
        if contrast_ratio(Color32::WHITE, self.rec) >= 4.5 {
            return Color32::WHITE;
        }
        let near_black = Color32::from_rgb(14, 15, 18);
        if contrast_ratio(near_black, self.rec) >= 4.5 {
            near_black
        } else {
            Color32::BLACK
        }
    }

    /// Accent-tinted background fill for changed words in Style's Proof sheet,
    /// preserving `>= 4.5:1` contrast with `self.fg` across all 18 themes.
    pub fn proof_highlight_fill(&self) -> Color32 {
        blend(
            self.card_composite_bg(),
            self.accent,
            if self.dark { 0.24 } else { 0.14 },
        )
    }

    /// Outer track border for segmented controls and disabled static pills,
    /// stepping `line -> muted -> fg` until `>= 3.1:1` against `bg`,
    /// `card_composite_bg()`, and `nav` across all 18 themes.
    pub fn segmented_track_stroke(&self) -> Color32 {
        let card_bg = self.card_composite_bg();
        let meets = |c: Color32| {
            contrast_ratio(c, self.bg) >= 3.1
                && contrast_ratio(c, card_bg) >= 3.1
                && contrast_ratio(c, self.nav) >= 3.1
        };
        if meets(self.line) {
            return self.line;
        }
        for step in 1..=20 {
            let cand = blend(self.line, self.muted, step as f32 * 0.05);
            if meets(cand) {
                return cand;
            }
        }
        for step in 1..=20 {
            let cand = blend(self.muted, self.fg, step as f32 * 0.05);
            if meets(cand) {
                return cand;
            }
        }
        self.fg
    }

    /// Theme-aware `(label_fg, ts_fg, dot, fill, stroke)` colors for Asymmetric Dialogue Thread
    /// turns (`You` on Microphone vs up to 4 distinct remote speaker colors), guaranteed `>= 4.5:1`
    /// WCAG AA contrast across all themes.
    pub fn speaker_thread_colors(&self, is_you: bool, speaker_slot: u8) -> SpeakerThreadStyle {
        let base_hue = if is_you {
            self.accent
        } else {
            match speaker_slot % 4 {
                0 => self.blue,
                1 => self.green,
                2 => self.amber,
                _ => self.rec,
            }
        };
        let fill = blend(self.surface, base_hue, if self.dark { 0.09 } else { 0.07 });
        let stroke = blend(self.line_soft(), base_hue, if self.dark { 0.45 } else { 0.36 });
        let label_fg = if contrast_ratio(base_hue, fill) >= 4.5 {
            base_hue
        } else {
            let mut chosen = self.fg;
            for step in 1..=20 {
                let candidate = blend(base_hue, self.fg, step as f32 * 0.05);
                if contrast_ratio(candidate, fill) >= 4.7 {
                    chosen = candidate;
                    break;
                }
            }
            chosen
        };
        let ts_fg = if contrast_ratio(self.faint, fill) >= 4.5 {
            self.faint
        } else {
            self.muted
        };
        SpeakerThreadStyle {
            label_fg,
            ts_fg,
            dot: label_fg,
            fill,
            stroke,
        }
    }

    /// Theme-aware colors for the Studio LED Keycap toggle switch (`widgets::pill_toggle`),
    /// guaranteed to meet >= 3.0:1 boundary contrast and >= 4.5:1 active LED indicator contrast.
    pub fn toggle_switch_colors(&self) -> ToggleSwitchColors {
        let card_bg = self.card_composite_bg();
        let slot_off_fill = if self.dark { self.bg } else { self.surface2 };
        let slot_on_fill = blend(slot_off_fill, self.accent, if self.dark { 0.24 } else { 0.20 });

        let mut slot_off_stroke = self.line;
        if contrast_ratio(slot_off_stroke, card_bg) < 3.0 {
            let mut resolved = None;
            for step in 1..=20 {
                let cand = blend(self.line, self.muted, step as f32 * 0.05);
                if contrast_ratio(cand, card_bg) >= 3.1 {
                    resolved = Some(cand);
                    break;
                }
            }
            if resolved.is_none() {
                for step in 1..=20 {
                    let cand = blend(self.muted, self.fg, step as f32 * 0.05);
                    if contrast_ratio(cand, card_bg) >= 3.1 {
                        resolved = Some(cand);
                        break;
                    }
                }
            }
            slot_off_stroke = resolved.unwrap_or(self.fg);
        }

        let slot_on_stroke = self.accent;
        let cap_off_fill = if self.dark { self.surface2 } else { self.surface };
        let cap_on_fill = self.surface;
        let cap_off_stroke = blend(cap_off_fill, slot_off_stroke, 0.65);
        let cap_on_stroke = self.accent;
        let led_off = blend(cap_off_fill, self.muted, if self.dark { 0.55 } else { 0.65 });
        let led_on = self.accent;
        let [r, g, b, _] = self.accent.to_array();
        let led_halo = Color32::from_rgba_unmultiplied(r, g, b, if self.dark { 72 } else { 48 });

        ToggleSwitchColors {
            slot_off_fill,
            slot_on_fill,
            slot_off_stroke,
            slot_on_stroke,
            cap_off_fill,
            cap_on_fill,
            cap_off_stroke,
            cap_on_stroke,
            led_off,
            led_on,
            led_halo,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ToggleSwitchColors {
    pub slot_off_fill: Color32,
    pub slot_on_fill: Color32,
    pub slot_off_stroke: Color32,
    pub slot_on_stroke: Color32,
    pub cap_off_fill: Color32,
    pub cap_on_fill: Color32,
    pub cap_off_stroke: Color32,
    pub cap_on_stroke: Color32,
    pub led_off: Color32,
    pub led_on: Color32,
    pub led_halo: Color32,
}

#[derive(Clone, Copy, Debug)]
pub struct SpeakerThreadStyle {
    pub label_fg: Color32,
    pub ts_fg: Color32,
    pub dot: Color32,
    pub fill: Color32,
    pub stroke: Color32,
}

fn linearize(channel: u8) -> f64 {
    let s = f64::from(channel) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(c: Color32) -> f64 {
    0.2126 * linearize(c.r()) + 0.7152 * linearize(c.g()) + 0.0722 * linearize(c.b())
}

pub(crate) fn contrast_ratio(a: Color32, b: Color32) -> f64 {
    let l1 = relative_luminance(a);
    let l2 = relative_luminance(b);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Mix two opaque colours: t = 0 gives `a`, t = 1 gives `b`.
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

pub fn visuals(p: &Palette) -> Visuals {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface2;
    v.extreme_bg_color = if p.textured {
        if p.dark {
            blend(p.bg, p.nav, 0.70)
        } else {
            blend(p.bg, p.surface2, 0.65)
        }
    } else {
        blend(p.bg, p.surface, 0.35)
    };
    v.faint_bg_color = p.surface2;
    v.code_bg_color = p.surface2;
    v.override_text_color = Some(p.fg);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = blend(p.surface, p.accent, 0.35);
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.window_stroke = Stroke::new(1.0_f32, p.line_soft());
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.text_cursor.stroke = Stroke::new(2.0_f32, p.accent);
    v.striped = false;

    let r = CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.corner_radius = r;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line_soft());
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.fg);

    w.inactive.corner_radius = r;
    w.inactive.bg_fill = p.surface2;
    w.inactive.weak_bg_fill = p.surface;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.line_soft());
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.fg);

    w.hovered.corner_radius = r;
    w.hovered.bg_fill = p.surface2;
    w.hovered.weak_bg_fill = p.surface2;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.line);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.fg);
    w.hovered.expansion = 0.0;

    w.active.corner_radius = r;
    w.active.bg_fill = blend(p.surface2, p.accent, 0.25);
    w.active.weak_bg_fill = blend(p.surface2, p.accent, 0.25);
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.5_f32, p.fg);
    w.active.expansion = 0.0;

    w.open.corner_radius = r;
    w.open.bg_fill = p.surface2;
    w.open.weak_bg_fill = p.surface2;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.fg);
    v
}

pub fn apply(ctx: &egui::Context, p: &Palette, zoom: f32) {
    let mut style = (*ctx.style()).clone();
    style.visuals = visuals(p);
    style.text_styles = [
        (TextStyle::Heading, FontId::new(27.0, FontFamily::Name("humanist".into()))),
        (TextStyle::Body, FontId::proportional(15.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.combo_width = 180.0;
    ctx.set_style(style);
    ctx.set_zoom_factor(zoom.clamp(0.75, 1.6));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_themes_meet_wcag_aa_contrast() {
        assert_eq!(ThemeId::ALL.len(), 39);
        assert_eq!(ThemeId::CURATED.len(), 8);

        for theme in ThemeId::ALL {
            assert_eq!(ThemeId::from_key(theme.key()), Some(theme));
            assert_eq!(ThemeId::from_key(theme.label()), Some(theme));
        }
        let themes = ThemeId::ALL.into_iter().map(|t| (t.label().to_owned(), t.palette(), Some(t)));
        let looks = [crate::look_style::Look::CommandDeck, crate::look_style::Look::Line].into_iter().flat_map(|look| {
            crate::look::ink::ROOMS.into_iter().flat_map(move |room| {
                [false, true].map(|night| {
                    let name = format!("{} {} {}", look.label(), room.name(), if night { "night" } else { "day" });
                    (name, crate::look::palette(look, night, room).expect("a redesign has colors"), None)
                })
            })
        });
        for (name, p, theme) in themes.chain(looks) {

            let fg_bg = contrast_ratio(p.fg, p.bg);
            let fg_sf = contrast_ratio(p.fg, p.surface);
            let fg_comp = contrast_ratio(p.fg, p.card_composite_bg());
            assert!(fg_bg >= 7.0, "{name}: fg vs bg = {fg_bg:.2} (< 7.0)");
            assert!(fg_sf >= 7.0, "{name}: fg vs surface = {fg_sf:.2} (< 7.0)");
            assert!(fg_comp >= 7.0, "{name}: fg vs card_composite_bg = {fg_comp:.2} (< 7.0)");

            let muted_bg = contrast_ratio(p.muted, p.bg);
            let muted_sf = contrast_ratio(p.muted, p.surface);
            let muted_comp = contrast_ratio(p.muted, p.card_composite_bg());
            assert!(muted_bg >= 4.5, "{name}: muted vs bg = {muted_bg:.2} (< 4.5)");
            assert!(muted_sf >= 4.5, "{name}: muted vs surface = {muted_sf:.2} (< 4.5)");
            assert!(muted_comp >= 4.5, "{name}: muted vs card_composite_bg = {muted_comp:.2} (< 4.5)");

            let faint_bg = contrast_ratio(p.faint, p.bg);
            let faint_sf = contrast_ratio(p.faint, p.surface);
            assert!(faint_bg >= 4.5, "{name}: faint vs bg = {faint_bg:.2} (< 4.5)");
            assert!(faint_sf >= 4.5, "{name}: faint vs surface = {faint_sf:.2} (< 4.5)");

            let accent_pair = contrast_ratio(p.accent_fg, p.accent);
            assert!(accent_pair >= 4.5, "{name}: accent_fg vs accent = {accent_pair:.2} (< 4.5)");
            let rec_pair = contrast_ratio(p.rec_fg(), p.rec);
            assert!(rec_pair >= 4.5, "{name}: rec_fg vs rec = {rec_pair:.2} (< 4.5)");
            let seg_active_bg = contrast_ratio(p.accent, p.bg);
            assert!(seg_active_bg >= 3.0, "{name}: accent vs bg (active segment) = {seg_active_bg:.2} (< 3.0)");

            // Recessed icon tab switch & clickable AI model chip contrast
            let inactive_tab_fg = blend(p.muted, p.fg, 0.20);
            let inactive_tab_cr = contrast_ratio(inactive_tab_fg, p.nav);
            let inactive_ico_cr = contrast_ratio(p.muted, p.nav);
            let active_tab_cr = contrast_ratio(p.fg, p.surface2);
            let active_ico_cr = contrast_ratio(p.accent, p.surface2);
            let chip_sf_cr = contrast_ratio(p.fg, p.surface);
            let chip_sf2_cr = contrast_ratio(p.fg, p.surface2);
            let track_stroke = p.segmented_track_stroke();
            let track_bg_cr = contrast_ratio(track_stroke, p.bg);
            let track_nav_cr = contrast_ratio(track_stroke, p.nav);
            let track_sf_cr = contrast_ratio(track_stroke, p.surface);
            assert!(inactive_tab_cr >= 4.5, "{name}: inactive tab fg vs nav = {inactive_tab_cr:.2} (< 4.5)");
            assert!(inactive_ico_cr >= 3.0, "{name}: inactive tab icon vs nav = {inactive_ico_cr:.2} (< 3.0)");
            assert!(active_tab_cr >= 4.5, "{name}: active tab fg vs surface2 = {active_tab_cr:.2} (< 4.5)");
            assert!(active_ico_cr >= 3.0, "{name}: active tab icon vs surface2 = {active_ico_cr:.2} (< 3.0)");
            assert!(chip_sf_cr >= 4.5, "{name}: AI chip fg vs surface = {chip_sf_cr:.2} (< 4.5)");
            assert!(chip_sf2_cr >= 4.5, "{name}: AI chip fg vs surface2 = {chip_sf2_cr:.2} (< 4.5)");
            assert!(track_bg_cr >= 3.0, "{name}: track stroke vs bg = {track_bg_cr:.2} (< 3.0)");
            assert!(track_nav_cr >= 3.0, "{name}: track stroke vs nav = {track_nav_cr:.2} (< 3.0)");
            assert!(track_sf_cr >= 3.0, "{name}: track stroke vs surface = {track_sf_cr:.2} (< 3.0)");

            // Modal alert banners (0.14-blended tint on surface) must meet WCAG AA via ensure_text_aa.
            for (kind, tint) in [("rec", p.rec), ("amber", p.amber), ("green", p.green)] {
                let banner_bg = blend(p.surface, tint, 0.14);
                let banner_fg = Palette::ensure_text_aa(tint, banner_bg, p.fg);
                let cr = contrast_ratio(banner_fg, banner_bg);
                assert!(
                    cr >= 4.5,
                    "{name}: modal {kind} banner fg vs fill = {cr:.2} (< 4.5)"
                );
            }
            // The Mac permission message: its words, and the plain "Steps" and "Not now" buttons.
            let notice_bg = crate::ui::permission_notice::fill(&p);
            for (part, color) in [("words", Palette::ensure_text_aa(p.fg, notice_bg, p.fg)), ("plain button", p.muted)] {
                let cr = contrast_ratio(color, notice_bg);
                assert!(cr >= 4.5, "{name}: permission message {part} vs fill = {cr:.2} (< 4.5)");
            }
            // History report-issue hover amber stroke against card_composite_bg
            let rep_fg = Palette::ensure_text_aa(p.amber, p.card_composite_bg(), p.fg);
            let rep_cr = contrast_ratio(rep_fg, p.card_composite_bg());
            assert!(
                rep_cr >= 4.5,
                "{name}: report icon amber fg vs card_composite_bg = {rep_cr:.2} (< 4.5)"
            );

            for (tag_label, is_you, slot) in [
                ("thread_you", true, 0u8),
                ("thread_sys_0", false, 0),
                ("thread_sys_1", false, 1),
                ("thread_sys_2", false, 2),
                ("thread_sys_3", false, 3),
            ] {
                let st = p.speaker_thread_colors(is_you, slot);
                let body_cr = contrast_ratio(p.fg, st.fill);
                let label_cr = contrast_ratio(st.label_fg, st.fill);
                let ts_cr = contrast_ratio(st.ts_fg, st.fill);
                assert!(body_cr >= 4.5, "{name}: {tag_label} body fg vs fill = {body_cr:.2} (< 4.5)");
                assert!(label_cr >= 4.5, "{name}: {tag_label} label_fg vs fill = {label_cr:.2} (< 4.5)");
                assert!(ts_cr >= 4.5, "{name}: {tag_label} ts_fg vs fill = {ts_cr:.2} (< 4.5)");
            }

            let tc = p.toggle_switch_colors();
            let led_cr = contrast_ratio(tc.led_on, tc.cap_on_fill);
            let slot_on_cr = contrast_ratio(tc.slot_on_stroke, p.card_composite_bg());
            let slot_off_cr = contrast_ratio(tc.slot_off_stroke, p.card_composite_bg());
            assert!(led_cr >= 4.5, "{name}: toggle led_on vs cap_on_fill = {led_cr:.2} (< 4.5)");
            assert!(slot_on_cr >= 3.0, "{name}: toggle slot_on_stroke vs card_composite_bg = {slot_on_cr:.2} (< 3.0)");
            assert!(slot_off_cr >= 3.0, "{name}: toggle slot_off_stroke vs card_composite_bg = {slot_off_cr:.2} (< 3.0)");

            // Sidebar active states: fg/muted text >= 4.5:1 on active fill, accent bar >= 3.0:1 on nav & active fill.
            let sb_fill = p.sidebar_active_fill();
            let sb_fg_cr = contrast_ratio(p.fg, sb_fill);
            let sb_muted_cr = contrast_ratio(p.muted, sb_fill);
            let sb_bar_nav_cr = contrast_ratio(p.accent, p.nav);
            let sb_bar_act_cr = contrast_ratio(p.accent, sb_fill);
            assert!(sb_fg_cr >= 4.5, "{name}: sidebar active fg vs fill = {sb_fg_cr:.2} (< 4.5)");
            assert!(sb_muted_cr >= 4.5, "{name}: sidebar active muted vs fill = {sb_muted_cr:.2} (< 4.5)");
            assert!(sb_bar_nav_cr >= 3.0, "{name}: sidebar accent bar vs nav = {sb_bar_nav_cr:.2} (< 3.0)");
            assert!(sb_bar_act_cr >= 3.0, "{name}: sidebar accent bar vs active fill = {sb_bar_act_cr:.2} (< 3.0)");

            // Heatmap legend: level 0 == surface2, level 4 == accent, peak cell >= 3.0:1 vs card & empty cell;
            // today's outline ring >= 4.5:1 against both card background and level-0 cell fill.
            let hm0 = p.heatmap_color(0);
            let hm4 = p.heatmap_color(4);
            assert_eq!(hm0, p.surface2, "{name}: heatmap level 0 must equal surface2");
            assert_eq!(hm4, p.accent, "{name}: heatmap level 4 must equal accent");
            assert_eq!(p.heatmap_color(99), hm4, "{name}: heatmap clamps > 4 to level 4");
            let hm_vs_card = contrast_ratio(hm4, p.card_composite_bg());
            let hm_vs_empty = contrast_ratio(hm4, hm0);
            assert!(hm_vs_card >= 3.0, "{name}: heatmap level 4 vs card = {hm_vs_card:.2} (< 3.0)");
            assert!(hm_vs_empty >= 3.0, "{name}: heatmap level 4 vs level 0 = {hm_vs_empty:.2} (< 3.0)");
            let today_ring = p.heatmap_today_ring();

            // Danger button & History jump-rail active/inactive counts must meet WCAG AA (4.5:1) across all 18 themes.
            let (danger_fg, danger_fill) = p.danger_btn_colors();
            let danger_cr = contrast_ratio(danger_fg, danger_fill);
            assert!(danger_cr >= 4.5, "{name}: danger_btn fg vs fill = {danger_cr:.2} (< 4.5)");
            for active in [true, false] {
                let (jump_fg, jump_fill) = p.jump_rail_count_colors(active);
                let jump_count_cr = contrast_ratio(jump_fg, jump_fill);
                assert!(
                    jump_count_cr >= 4.5,
                    "{name}: jump rail count (active={active}) vs fill = {jump_count_cr:.2} (< 4.5)"
                );
            }
            let ring_vs_card = contrast_ratio(today_ring, p.card_composite_bg());
            let ring_vs_empty = contrast_ratio(today_ring, hm0);
            assert!(ring_vs_card >= 4.5, "{name}: heatmap today ring vs card = {ring_vs_card:.2} (< 4.5)");
            assert!(ring_vs_empty >= 4.5, "{name}: heatmap today ring vs level 0 = {ring_vs_empty:.2} (< 4.5)");

            // Folder dots (slots 0..=4): >= 3.0:1 UI contrast on cards and sidebar nav.
            for slot in 0u8..=4 {
                let dot = p.folder_dot(slot);
                let dot_card_cr = contrast_ratio(dot, p.card_composite_bg());
                let dot_nav_cr = contrast_ratio(dot, p.nav);
                assert!(dot_card_cr >= 3.0, "{name}: folder_dot({slot}) vs card = {dot_card_cr:.2} (< 3.0)");
                assert!(dot_nav_cr >= 3.0, "{name}: folder_dot({slot}) vs nav = {dot_nav_cr:.2} (< 3.0)");
            }

            // Task due badges (Overdue = rec, Due today = amber, neutral = None) & tinted action banners:
            // must meet WCAG AA (>= 4.5:1) across all 18 themes.
            let badge_alpha = if p.dark { 0.14 } else { 0.07 };
            for (label, tint) in [
                ("overdue_rec", Some(p.rec)),
                ("due_today_amber", Some(p.amber)),
                ("neutral_due", None),
            ] {
                let fill = tint.map_or(p.surface2, |c| blend(p.surface, c, badge_alpha));
                let fg = Palette::ensure_text_aa(tint.unwrap_or(p.muted), fill, p.fg);
                let cr = contrast_ratio(fg, fill);
                assert!(cr >= 4.5, "{name}: task badge {label} fg vs fill = {cr:.2} (< 4.5)");
            }
            for (label, tone) in [("undo_accent", p.accent), ("warn_amber", p.amber)] {
                let fill = blend(p.surface, tone, if p.dark { 0.12 } else { 0.08 });
                let fg = Palette::ensure_text_aa(tone, fill, p.fg);
                let cr = contrast_ratio(fg, fill);
                assert!(cr >= 4.5, "{name}: banner {label} fg vs fill = {cr:.2} (< 4.5)");
            }

            // Info banner card text & CTA readability.
            let banner_bg = p.info_banner_fill();
            let banner_fg_cr = contrast_ratio(p.fg, banner_bg);
            let banner_muted_cr = contrast_ratio(p.muted, banner_bg);
            let banner_accent_cr = contrast_ratio(p.accent, banner_bg);
            assert!(banner_fg_cr >= 4.5, "{name}: info banner fg vs fill = {banner_fg_cr:.2} (< 4.5)");
            assert!(banner_muted_cr >= 4.5, "{name}: info banner muted vs fill = {banner_muted_cr:.2} (< 4.5)");
            assert!(banner_accent_cr >= 3.0, "{name}: info banner accent vs fill = {banner_accent_cr:.2} (< 3.0)");

            // Spotlight scrim opacity + tour callout card readability.
            let scrim = p.spotlight_scrim();
            assert!(scrim.a() >= 140 && scrim.a() <= 210, "{name}: spotlight_scrim alpha out of range ({})", scrim.a());
            let callout_bg = p.tour_callout_fill();
            let callout_fg_cr = contrast_ratio(p.fg, callout_bg);
            let callout_muted_cr = contrast_ratio(p.muted, callout_bg);
            let callout_border_cr = contrast_ratio(p.accent, callout_bg);
            assert!(callout_fg_cr >= 4.5, "{name}: tour callout fg vs fill = {callout_fg_cr:.2} (< 4.5)");
            assert!(callout_muted_cr >= 4.5, "{name}: tour callout muted vs fill = {callout_muted_cr:.2} (< 4.5)");
            assert!(callout_border_cr >= 3.0, "{name}: tour callout border vs fill = {callout_border_cr:.2} (< 3.0)");

            // Disabled button contrast (must never drop below WCAG AA 4.5:1).
            let dis_fill = p.disabled_btn_fill();
            let dis_fg = p.disabled_btn_fg();
            let dis_fill_cr = contrast_ratio(dis_fg, dis_fill);
            let dis_sf_cr = contrast_ratio(dis_fg, p.surface);
            let dis_comp_cr = contrast_ratio(dis_fg, p.card_composite_bg());
            assert!(dis_fill_cr >= 4.5, "{name}: disabled_btn_fg vs disabled_btn_fill = {dis_fill_cr:.2} (< 4.5)");
            assert!(dis_sf_cr >= 4.5, "{name}: disabled_btn_fg vs surface = {dis_sf_cr:.2} (< 4.5)");
            assert!(dis_comp_cr >= 4.5, "{name}: disabled_btn_fg vs card_composite_bg = {dis_comp_cr:.2} (< 4.5)");

            // Pill badges (resting + hovered across default, semantic, and folder_dot tints): >= 4.5:1 text contrast.
            let tints = [
                ("none", None),
                ("accent", Some(p.accent)),
                ("green", Some(p.green)),
                ("rec", Some(p.rec)),
                ("amber", Some(p.amber)),
                ("blue", Some(p.blue)),
                ("dot0", Some(p.folder_dot(0))),
                ("dot1", Some(p.folder_dot(1))),
                ("dot2", Some(p.folder_dot(2))),
                ("dot3", Some(p.folder_dot(3))),
                ("dot4", Some(p.folder_dot(4))),
            ];
            for (t_lbl, tint) in tints {
                for hovered in [false, true] {
                    let (b_fg, b_fill, _) = crate::ui::widgets::badge_colors(&p, tint, hovered);
                    let cr = contrast_ratio(b_fg, b_fill);
                    assert!(
                        cr >= 4.5,
                        "{name}: badge_colors({t_lbl}, hovered={hovered}) = {cr:.2} (< 4.5)"
                    );
                }
            }

            // Style Proof sheet, segmented controls, and amber status/conflict subtitles across all themes.
            let fg_sf2 = contrast_ratio(p.fg, p.surface2);
            let muted_nav = contrast_ratio(p.muted, p.nav);
            let muted_sf2 = contrast_ratio(p.muted, p.surface2);
            let accent_sf2 = contrast_ratio(p.accent, p.surface2);
            let fg_proof = contrast_ratio(p.fg, p.proof_highlight_fill());
            let amber_comp = contrast_ratio(p.amber, p.card_composite_bg());
            let amber_sf = contrast_ratio(p.amber, p.surface);
            let seg_stroke = p.segmented_track_stroke();
            let seg_bg = contrast_ratio(seg_stroke, p.bg);
            let seg_comp = contrast_ratio(seg_stroke, p.card_composite_bg());
            let seg_nav = contrast_ratio(seg_stroke, p.nav);
            assert!(fg_sf2 >= 4.5, "{name}: fg vs surface2 = {fg_sf2:.2} (< 4.5)");
            assert!(muted_nav >= 4.5, "{name}: muted vs nav = {muted_nav:.2} (< 4.5)");
            assert!(muted_sf2 >= 4.5, "{name}: muted vs surface2 = {muted_sf2:.2} (< 4.5)");
            assert!(accent_sf2 >= 3.0, "{name}: accent vs surface2 = {accent_sf2:.2} (< 3.0)");
            assert!(fg_proof >= 4.5, "{name}: fg vs proof_highlight_fill = {fg_proof:.2} (< 4.5)");
            assert!(amber_comp >= 4.5, "{name}: amber vs card_composite_bg = {amber_comp:.2} (< 4.5)");
            assert!(amber_sf >= 4.5, "{name}: amber vs surface = {amber_sf:.2} (< 4.5)");
            assert!(seg_bg >= 3.0, "{name}: segmented_track_stroke vs bg = {seg_bg:.2} (< 3.0)");
            assert!(seg_comp >= 3.0, "{name}: segmented_track_stroke vs card_composite_bg = {seg_comp:.2} (< 3.0)");
            assert!(seg_nav >= 3.0, "{name}: segmented_track_stroke vs nav = {seg_nav:.2} (< 3.0)");

            // Prompt Lab tinted action banners, Recovery card heading, Diff lines, and matched-files text.
            for (tone_name, tone) in [
                ("green", p.green),
                ("amber", p.amber),
                ("rec", p.rec),
                ("accent", p.accent),
            ] {
                let banner_fill = blend(p.surface, tone, if p.dark { 0.12 } else { 0.08 });
                let banner_txt = Palette::ensure_text_aa(tone, banner_fill, p.fg);
                let cr = contrast_ratio(banner_txt, banner_fill);
                assert!(cr >= 4.5, "{name}: tinted_action_banner({tone_name}) = {cr:.2} (< 4.5)");
            }
            let rec_fill = blend(p.surface, p.amber, if p.dark { 0.09 } else { 0.06 });
            let rec_hdr = Palette::ensure_text_aa(p.amber, rec_fill, p.fg);
            let rec_cr = contrast_ratio(rec_hdr, rec_fill);
            assert!(rec_cr >= 4.5, "{name}: recovery heading = {rec_cr:.2} (< 4.5)");
            let diff_rem = Palette::ensure_text_aa(p.rec, p.surface2, p.fg);
            let diff_add = Palette::ensure_text_aa(p.green, p.surface2, p.fg);
            assert!(
                contrast_ratio(diff_rem, p.surface2) >= 4.5,
                "{name}: diff removed < 4.5"
            );
            assert!(
                contrast_ratio(diff_add, p.surface2) >= 4.5,
                "{name}: diff added < 4.5"
            );
            let matched_txt = Palette::ensure_text_aa(p.accent, p.surface, p.fg);
            assert!(
                contrast_ratio(matched_txt, p.surface) >= 4.5,
                "{name}: matched project caption < 4.5"
            );
            let card_bg = p.card_composite_bg();
            let assistant_err = Palette::ensure_text_aa(p.rec, card_bg, p.fg);
            let assistant_err_cr = contrast_ratio(assistant_err, card_bg);
            assert!(
                assistant_err_cr >= 4.5,
                "{name}: Screen Assistant card error text = {assistant_err_cr:.2} (< 4.5)"
            );

            // What's New & Insights badge_colors (accent, green) + Option C ribbon dot tokens across all 18 themes.
            for (b_name, tint) in [("accent", p.accent), ("green", p.green)] {
                let (fill, fg, _) = crate::ui::widgets::badge_colors(&p, Some(tint), false);
                let ratio = contrast_ratio(fg, fill);
                assert!(ratio >= 4.5, "{name}: badge_colors({b_name}) = {ratio:.2} (< 4.5)");
            }
            for (dot_name, col) in [
                ("blue", p.blue),
                ("green", p.green),
                ("amber", p.amber),
                ("accent", p.accent),
            ] {
                let ratio = contrast_ratio(col, p.card_composite_bg());
                assert!(ratio >= 3.0, "{name}: ribbon dot {dot_name} vs card_composite_bg = {ratio:.2} (< 3.0)");
            }

            let line_bg = contrast_ratio(p.line, p.bg);
            let line_sf = contrast_ratio(p.line, p.surface);
            match theme {
                Some(ThemeId::Paper) => {
                    assert!(line_bg >= 1.9 && line_sf >= 2.1, "{name}: preserved line contrast drifted ({line_bg:.2}, {line_sf:.2})");
                }
                Some(ThemeId::Midnight) => {
                    assert!(line_bg >= 2.8 && line_sf >= 2.5, "{name}: preserved line contrast drifted ({line_bg:.2}, {line_sf:.2})");
                }
                _ => {
                    assert!(line_bg >= 3.0, "{name}: line vs bg = {line_bg:.2} (< 3.0)");
                    assert!(line_sf >= 3.0, "{name}: line vs surface = {line_sf:.2} (< 3.0)");
                }
            }

            if matches!(
                theme,
                Some(ThemeId::ClassicBlueprint
                    | ThemeId::BlueprintPaper
                    | ThemeId::CadSlate
                    | ThemeId::CadPaper
                    | ThemeId::GraphiteDesk
                    | ThemeId::VellumGraph
                    | ThemeId::Espresso
                    | ThemeId::Nordic
                    | ThemeId::Plum
                    | ThemeId::Ocean
                    | ThemeId::Obsidian
                    | ThemeId::Mist
                    | ThemeId::Blossom
                    | ThemeId::AtelierObsidian
                    | ThemeId::AtelierCobalt
                    | ThemeId::AtelierSpruce
                    | ThemeId::ArchivalVellum
                    | ThemeId::LinenPress
                    | ThemeId::LimestoneStudio
                    | ThemeId::MidnightBeacon
                    | ThemeId::WoodcutParchment
                    | ThemeId::KanagawaWave
                    | ThemeId::RosePine
                    | ThemeId::MochaVelvet
                    | ThemeId::PrismTrip
                    | ThemeId::FlexokiPaper
                    | ThemeId::RoseDawn
                    | ThemeId::TitaniumBlack
                    | ThemeId::ArcticFjord
                    | ThemeId::WalnutBrass
                    | ThemeId::GildedLedger
                    | ThemeId::RoseQuartz
                    | ThemeId::CottonPress
                    | ThemeId::KilnClay)
            ) {
                for (label, color) in [
                    ("accent", p.accent),
                    ("rec", p.rec),
                    ("amber", p.amber),
                    ("green", p.green),
                    ("blue", p.blue),
                ] {
                    let vs_bg = contrast_ratio(color, p.bg);
                    let vs_sf = contrast_ratio(color, p.surface);
                    assert!(vs_bg >= 4.5, "{name}: {label} vs bg = {vs_bg:.2} (< 4.5)");
                    assert!(vs_sf >= 4.5, "{name}: {label} vs surface = {vs_sf:.2} (< 4.5)");
                }
            }
        }
    }

    #[test]
    fn legacy_and_blueprint_themes_roundtrip_serde() {
        for raw in ["\"WarmCharcoal\"", "\"ClassicBlueprint\"", "\"VellumGraph\""] {
            let parsed: ThemeId = serde_json::from_str(raw).unwrap();
            assert_eq!(ThemeId::from_key(parsed.key()), Some(parsed));
        }
    }

    #[test]
    fn default_layout_is_sidebar_while_saved_layouts_preserve() {
        assert_eq!(LayoutId::default(), LayoutId::Sidebar);
        assert_eq!(crate::storage::Settings::default().layout, LayoutId::Sidebar);
        let legacy_desk: crate::storage::Settings =
            serde_json::from_str(r#"{"layout":"Desk"}"#).unwrap();
        assert_eq!(legacy_desk.layout, LayoutId::Desk);
        let legacy_focus: crate::storage::Settings =
            serde_json::from_str(r#"{"layout":"Focus"}"#).unwrap();
        assert_eq!(legacy_focus.layout, LayoutId::Desk);
        let saved_compact: crate::storage::Settings =
            serde_json::from_str(r#"{"layout":"Compact"}"#).unwrap();
        assert_eq!(saved_compact.layout, LayoutId::Compact);
    }

    #[test]
    fn layout_min_and_default_inner_sizes_are_valid_and_ordered() {
        assert_eq!(LayoutId::Desk.min_inner_size(), [760.0, 560.0]);
        assert_eq!(LayoutId::Sidebar.min_inner_size(), [820.0, 560.0]);
        assert_eq!(LayoutId::Compact.min_inner_size(), [480.0, 560.0]);

        assert_eq!(LayoutId::Desk.default_inner_size(), [920.0, 720.0]);
        assert_eq!(LayoutId::Sidebar.default_inner_size(), [960.0, 720.0]);
        assert_eq!(LayoutId::Compact.default_inner_size(), [480.0, 760.0]);

        for layout in LayoutId::ALL {
            let min = layout.min_inner_size();
            let def = layout.default_inner_size();
            assert!(
                def[0] >= min[0] && def[1] >= min[1],
                "{layout:?}: default {def:?} smaller than min {min:?}"
            );
        }
    }

    #[test]
    fn tactile_3d_studio_themes_partition_into_four_dark_and_four_light() {
        assert_eq!(ThemeId::ALL[0], ThemeId::MidnightBeacon);
        assert_eq!(crate::storage::Settings::default().theme, ThemeId::MidnightBeacon);
        assert!(!crate::storage::Settings::default().high_contrast);
        let legacy: crate::storage::Settings =
            serde_json::from_str(r#"{"theme":"ClassicBlueprint"}"#).unwrap();
        assert_eq!(legacy.theme, ThemeId::ClassicBlueprint);
        assert!(!legacy.is_high_contrast());
        let legacy_hc: crate::storage::Settings =
            serde_json::from_str(r#"{"theme":"HighContrast"}"#).unwrap();
        assert!(legacy_hc.is_high_contrast());
        assert_eq!(legacy_hc.effective_theme(), ThemeId::HighContrast);
        let textured: Vec<ThemeId> = ThemeId::ALL
            .into_iter()
            .filter(|t| t.is_textured())
            .collect();
        assert_eq!(textured.len(), 21);
        assert_eq!(textured.iter().filter(|t| t.palette().dark).count(), 11);
        assert_eq!(textured.iter().filter(|t| !t.palette().dark).count(), 10);
        let tactile: Vec<ThemeId> = ThemeId::ALL
            .into_iter()
            .filter(|t| t.is_tactile_3d())
            .collect();
        assert_eq!(tactile.len(), 8);
        assert_eq!(tactile.iter().filter(|t| t.palette().dark).count(), 4);
        assert_eq!(tactile.iter().filter(|t| !t.palette().dark).count(), 4);
        for t in ThemeId::ALL {
            let p = t.palette();
            assert_eq!(p.textured, t.is_textured());
            assert_eq!(p.tactile_3d, t.is_tactile_3d());
            assert_eq!(p.motif, t.motif());
            if t.is_tactile_3d() {
                let expected_card_a = if p.dark { 214 } else { 235 };
                let expected_hero_a = if p.dark { 210 } else { 232 };
                assert_eq!(
                    p.card_fill().a(),
                    expected_card_a,
                    "{}: tactile 3D cards must use blind-tested alpha {expected_card_a}",
                    t.label()
                );
                assert_eq!(
                    p.hero_fill().a(),
                    expected_hero_a,
                    "{}: tactile 3D hero must use blind-tested alpha {expected_hero_a}",
                    t.label()
                );
                assert_eq!(
                    p.card_composite_bg(),
                    blend(p.bg, p.surface, f32::from(expected_card_a) / 255.0),
                    "{}: vellum composite must match blended card alpha",
                    t.label()
                );
                assert_ne!(
                    p.material,
                    MaterialTexture::None,
                    "{}: tactile 3D theme must specify a MaterialTexture",
                    t.label()
                );
                let (_, minor_w, major_w) = t.grid_style().expect("tactile 3D grid_style");
                if p.dark {
                    assert!(
                        minor_w >= 22 && major_w >= 46,
                        "{}: dark balanced studio pigment weights ({minor_w}, {major_w}) out of range",
                        t.label()
                    );
                } else {
                    assert!(
                        (12..=16).contains(&minor_w) && (26..=32).contains(&major_w),
                        "{}: light subtle watermark pigment weights ({minor_w}, {major_w}) out of range",
                        t.label()
                    );
                }
            }
            if t.is_textured() {
                assert!(t.grid_style().is_some(), "{}: textured theme must define drafting grid", t.label());
                let json = serde_json::to_string(&t).unwrap();
                assert_eq!(serde_json::from_str::<ThemeId>(&json).unwrap(), t);
                let ex = visuals(&p).extreme_bg_color;
                assert!(contrast_ratio(p.fg, ex) >= 7.0, "{}: fg vs extreme_bg_color < 7.0", t.label());
                assert!(contrast_ratio(p.muted, ex) >= 4.5, "{}: muted vs extreme_bg_color < 4.5", t.label());
                assert!(contrast_ratio(p.faint, ex) >= 4.5, "{}: faint vs extreme_bg_color < 4.5", t.label());
            }
        }
    }

    #[test]
    fn curated_shelf_has_8_tactile_3d_themes_4_dark_4_light_and_all_pass_wcag_aa() {
        assert_eq!(ThemeId::CURATED.len(), 8);
        assert_eq!(ThemeId::CURATED.iter().filter(|t| t.palette().dark).count(), 4);
        assert_eq!(ThemeId::CURATED.iter().filter(|t| !t.palette().dark).count(), 4);
        assert!(!ThemeId::CURATED.contains(&ThemeId::HighContrast));
        for (key, expected, dark, motif, material) in [
            ("midnight-beacon", ThemeId::MidnightBeacon, true, CanvasMotif::BeaconFresnel, MaterialTexture::CopperplateStipple),
            ("titanium-black", ThemeId::TitaniumBlack, true, CanvasMotif::TopographicContours, MaterialTexture::BrushedMetal),
            ("arctic-fjord", ThemeId::ArcticFjord, true, CanvasMotif::IsometricDraft, MaterialTexture::BrushedMetal),
            ("walnut-brass", ThemeId::WalnutBrass, true, CanvasMotif::GoldenRatioPlate, MaterialTexture::WoodLeather),
            ("gilded-ledger", ThemeId::GildedLedger, false, CanvasMotif::WoodcutPress, MaterialTexture::CopperplateStipple),
            ("rose-quartz", ThemeId::RoseQuartz, false, CanvasMotif::GoldenRatioPlate, MaterialTexture::WoodLeather),
            ("cotton-press", ThemeId::CottonPress, false, CanvasMotif::BeaconFresnel, MaterialTexture::BrushedMetal),
            ("kiln-clay", ThemeId::KilnClay, false, CanvasMotif::AcousticSchematic, MaterialTexture::VellumFiber),
        ] {
            assert_eq!(ThemeId::from_key(key), Some(expected));
            assert_eq!(ThemeId::from_key(expected.label()), Some(expected));
            assert!(expected.is_textured());
            assert!(expected.is_tactile_3d());
            assert_eq!(expected.palette().dark, dark);
            assert_eq!(expected.palette().motif, motif);
            assert_eq!(expected.palette().material, material);
            assert!(!expected.subtitle().is_empty());
        }
        // Legacy saved themes & aliases still deserialize losslessly.
        for (raw, mapped) in [
            (r#""CypressJade""#, ThemeId::ArcticFjord),
            (r#""CeramicDaylight""#, ThemeId::GildedLedger),
            (r#""AlabasterStone""#, ThemeId::RoseQuartz),
            (r#""SageMineral""#, ThemeId::KilnClay),
        ] {
            assert_eq!(serde_json::from_str::<ThemeId>(raw).unwrap(), mapped);
        }
        // Legacy saved themes & GildedHarbor alias still deserialize losslessly.
        assert_eq!(
            serde_json::from_str::<ThemeId>(r#""GildedHarbor""#).unwrap(),
            ThemeId::WoodcutParchment
        );
        assert_eq!(ThemeId::from_key("gilded-harbor"), Some(ThemeId::WoodcutParchment));
        assert_eq!(
            serde_json::from_str::<ThemeId>(r#""AtelierObsidian""#).unwrap(),
            ThemeId::AtelierObsidian
        );
        // Legacy saved theme next() lands on CURATED[0] (MidnightBeacon) instead of skipping it.
        assert_eq!(ThemeId::ClassicBlueprint.next(), ThemeId::MidnightBeacon);
        assert_eq!(ThemeId::MidnightBeacon.next(), ThemeId::TitaniumBlack);
    }
}
