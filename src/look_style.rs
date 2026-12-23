//! Which of Draftr's three looks is on. Kept apart from `theme.rs` so `draftr-cli` can share it.
//!
//! The look never changes `theme`, `layout`, `lantern_style` or `sound_pack`, so going back to
//! Original always brings back exactly what was there before.
use serde::{Deserialize, Deserializer, Serialize};

/// Original, or one of the two redesigns.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    #[default]
    Original,
    CommandDeck,
    Line,
}

/// Day or night colors for the two redesigns. `Auto` is the one each was designed around.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum LookShade {
    #[default]
    Auto,
    Day,
    Night,
}

/// Which pages a redesign shows: the ones drawn for it, or the ones Original has in its colors.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum LookPages {
    #[default]
    New,
    Classic,
}

#[allow(dead_code)] // draftr-cli only reads and writes the saved value
impl Look {
    pub const ALL: [Self; 3] = [Self::Original, Self::CommandDeck, Self::Line];

    pub fn key(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::CommandDeck => "command_deck",
            Self::Line => "line",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase().replace([' ', '-'], "_");
        Self::ALL.into_iter().find(|l| l.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::CommandDeck => "Command deck",
            Self::Line => "The Line",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::Original => "Draftr as you know it, with your color scheme and layout",
            Self::CommandDeck => "Cut corners, cool light and a two-eyed helper",
            Self::Line => "One pen line that listens, and a color for every room",
        }
    }
}

#[allow(dead_code)]
impl LookShade {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Day, Self::Night];

    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Day => "day",
            Self::Night => "night",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Day => "Day",
            Self::Night => "Night",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|l| l.key() == s)
    }

    /// Command deck was designed at night, the Line in daylight.
    pub fn is_night(self, look: Look) -> bool {
        match self {
            Self::Auto => look == Look::CommandDeck,
            Self::Day => false,
            Self::Night => true,
        }
    }
}

#[allow(dead_code)]
impl LookPages {
    pub const ALL: [Self; 2] = [Self::New, Self::Classic];

    pub fn key(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Classic => "classic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Classic => "Classic",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|l| l.key() == s)
    }
}

// A look from a newer Draftr must never make the whole settings file unreadable.
impl<'de> Deserialize<'de> for Look {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(v.as_str().and_then(Self::from_key).unwrap_or_default())
    }
}

impl<'de> Deserialize<'de> for LookShade {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(v.as_str().and_then(Self::from_key).unwrap_or_default())
    }
}

impl<'de> Deserialize<'de> for LookPages {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(v.as_str().and_then(Self::from_key).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_names_round_trip_and_unknown_ones_fall_back() {
        for look in Look::ALL {
            let json = serde_json::to_string(&look).unwrap();
            assert_eq!(json, format!("\"{}\"", look.key()));
            assert_eq!(serde_json::from_str::<Look>(&json).unwrap(), look);
            assert_eq!(Look::from_key(look.key()), Some(look));
        }
        for shade in LookShade::ALL {
            let json = serde_json::to_string(&shade).unwrap();
            assert_eq!(json, format!("\"{}\"", shade.key()));
            assert_eq!(serde_json::from_str::<LookShade>(&json).unwrap(), shade);
        }
        for pages in LookPages::ALL {
            let json = serde_json::to_string(&pages).unwrap();
            assert_eq!(json, format!("\"{}\"", pages.key()));
            assert_eq!(serde_json::from_str::<LookPages>(&json).unwrap(), pages);
        }
        for odd in ["\"hologram\"", "7", "null", "{\"a\":1}", "\"\""] {
            assert_eq!(serde_json::from_str::<LookPages>(odd).unwrap(), LookPages::New, "{odd}");
            assert_eq!(serde_json::from_str::<Look>(odd).unwrap(), Look::Original, "{odd}");
            assert_eq!(serde_json::from_str::<LookShade>(odd).unwrap(), LookShade::Auto, "{odd}");
        }
    }

    #[test]
    fn each_redesign_starts_in_the_light_it_was_designed_for() {
        assert!(LookShade::Auto.is_night(Look::CommandDeck));
        assert!(!LookShade::Auto.is_night(Look::Line));
        for look in [Look::CommandDeck, Look::Line] {
            assert!(LookShade::Night.is_night(look));
            assert!(!LookShade::Day.is_night(look));
        }
    }
}
