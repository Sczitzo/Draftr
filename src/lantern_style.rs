use serde::{Deserialize, Serialize};

/// Selectable voice-indicator animation style for the floating Lantern card.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum LanternStyle {
    Lissajous,
    Chladni,
    Spirograph,
    Lorenz,
    Phyllotaxis,
    Fourier,
    #[default]
    #[serde(
        alias = "word_plotter",
        alias = "letter_plotter",
        alias = "cad_plotter"
    )]
    ClassicRing,
}

impl LanternStyle {
    pub const ALL: [Self; 7] = [
        Self::ClassicRing,
        Self::Lissajous,
        Self::Chladni,
        Self::Spirograph,
        Self::Lorenz,
        Self::Phyllotaxis,
        Self::Fourier,
    ];

    pub fn id(self) -> &'static str {
        match self {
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
