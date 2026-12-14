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
    LiquidPrism,
    #[default]
    #[serde(
        alias = "word_plotter",
        alias = "letter_plotter",
        alias = "cad_plotter"
    )]
    ClassicRing,
}

impl LanternStyle {
    pub const ALL: [Self; 8] = [
        Self::ClassicRing,
        Self::Lissajous,
        Self::Chladni,
        Self::Spirograph,
        Self::Lorenz,
        Self::Phyllotaxis,
        Self::Fourier,
        Self::LiquidPrism,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Lissajous => "lissajous",
            Self::Chladni => "chladni",
            Self::Spirograph => "spirograph",
            Self::Lorenz => "lorenz",
            Self::Phyllotaxis => "phyllotaxis",
            Self::Fourier => "fourier",
            Self::LiquidPrism => "liquid_prism",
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
            Self::LiquidPrism => "Kaleidoscope Liquid Light",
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
            Self::LiquidPrism => {
                "Six-fold sacred-geometry oil-projection mandala shifting across magenta, solar gold, mint, and cyan harmonics."
            }
            Self::ClassicRing => {
                "Original 31 px wobbling circle and five vertical equalizer bars."
            }
        }
    }

    #[allow(dead_code)]
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&st| st == self).unwrap_or(0)
    }

    #[allow(dead_code)]
    pub fn step(self, delta: isize) -> Self {
        let len = Self::ALL.len() as isize;
        let next = (self.index() as isize + delta).rem_euclid(len) as usize;
        Self::ALL[next]
    }
}

#[cfg(test)]
mod tests {
    use super::LanternStyle;

    #[test]
    fn index_and_step_wrap_at_both_ends() {
        assert_eq!(LanternStyle::ClassicRing.index(), 0);
        assert_eq!(LanternStyle::LiquidPrism.index(), LanternStyle::ALL.len() - 1);

        assert_eq!(LanternStyle::ClassicRing.step(1), LanternStyle::Lissajous);
        assert_eq!(LanternStyle::ClassicRing.step(-1), LanternStyle::LiquidPrism);
        assert_eq!(LanternStyle::LiquidPrism.step(1), LanternStyle::ClassicRing);
        assert_eq!(LanternStyle::LiquidPrism.step(-1), LanternStyle::Fourier);

        let n = LanternStyle::ALL.len() as isize;
        for &style in &LanternStyle::ALL {
            assert_eq!(style.step(n), style);
            assert_eq!(style.step(-n), style);
            assert_eq!(style.step(n + 2), style.step(2));
            assert_eq!(style.step(-(n + 2)), style.step(-2));
        }
    }
}
