//! Colours of a shot.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Name of a colour table (LUT) inside a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LutId(pub String);

/// Usual names of log colours, without their version number.
const LOG_WORDS: [&str; 10] = [
    "log", "logc", "clog", "dlog", "dlogm", "flog", "llog", "nlog", "slog", "vlog",
];

impl LutId {
    /// Whether the name tells that the table expects log colours, as in "D-Log to Rec.709".
    #[must_use]
    pub fn seems_made_for_log(&self) -> bool {
        let name = self.0.to_lowercase();
        name.split(|letter: char| !letter.is_alphanumeric())
            .map(|word| word.trim_end_matches(|letter: char| letter.is_ascii_digit()))
            .any(|word| LOG_WORDS.contains(&word))
    }
}

/// Colour choices for a shot. The default changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Look {
    /// Brightness in hundredths of a stop, from -300 to 300.
    pub exposure: i16,
    /// Brightening of the dark areas only, from 0 to 100.
    pub shadows: u8,
    /// From -100 (cold) to 100 (warm).
    pub temperature: i8,
    /// From -100 (flat) to 100 (strong).
    pub contrast: i8,
    /// Strength of the colours, from 0 (grey) to 200; 100 changes nothing.
    pub saturation: u8,
    /// Strengthening of the pale colours only, from 0 to 100.
    pub vibrance: u8,
    /// Blue in the dark areas and warmth in the bright ones, from 0 to 100.
    pub split_tone: u8,
    /// Soft light spreading around the bright areas, from 0 to 100.
    pub glow: u8,
    /// Colour table giving a style, besides the one that converts the camera's log colours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lut: Option<LutId>,
    /// Share of the table in the result, from 0 to 100.
    pub lut_strength: u8,
    /// Whether the table expects log colours. It then takes the place of the camera's table.
    pub lut_on_log: bool,
}

/// A named set of style settings. Loading one replaces them; each can then be adjusted.
///
/// Exposure, shadows and temperature are not included: they correct a given shot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    /// Name shown to the user.
    pub name: &'static str,
    /// See [`Look::contrast`].
    pub contrast: i8,
    /// See [`Look::saturation`].
    pub saturation: u8,
    /// See [`Look::vibrance`].
    pub vibrance: u8,
    /// See [`Look::split_tone`].
    pub split_tone: u8,
    /// See [`Look::glow`].
    pub glow: u8,
}

/// The available presets. The first one is neutral.
pub const PRESETS: [Preset; 2] = [
    Preset {
        name: "Natural",
        contrast: 0,
        saturation: 100,
        vibrance: 0,
        split_tone: 0,
        glow: 0,
    },
    Preset {
        name: "Fantasy",
        contrast: 50,
        saturation: 124,
        vibrance: 30,
        split_tone: 50,
        glow: 50,
    },
];

impl Default for Look {
    fn default() -> Self {
        Self {
            exposure: 0,
            shadows: 0,
            temperature: 0,
            contrast: 0,
            saturation: 100,
            vibrance: 0,
            split_tone: 0,
            glow: 0,
            lut: None,
            lut_strength: 100,
            lut_on_log: false,
        }
    }
}

impl Look {
    /// Whether it leaves the picture as it is.
    #[must_use]
    pub fn is_neutral(&self) -> bool {
        let without_lut = Self {
            lut_strength: 100,
            lut_on_log: false,
            ..self.clone()
        };
        without_lut == Self::default()
    }

    /// The preset whose settings these are, if they have not been adjusted.
    #[must_use]
    pub fn preset(&self) -> Option<Preset> {
        PRESETS.into_iter().find(|preset| {
            preset.contrast == self.contrast
                && preset.saturation == self.saturation
                && preset.vibrance == self.vibrance
                && preset.split_tone == self.split_tone
                && preset.glow == self.glow
        })
    }

    /// First setting outside its limits.
    pub(crate) fn invalid_setting(&self) -> Option<&'static str> {
        let checks = [
            ("exposure", (-300..=300).contains(&self.exposure)),
            ("shadows", self.shadows <= 100),
            ("temperature", (-100..=100).contains(&self.temperature)),
            ("contrast", (-100..=100).contains(&self.contrast)),
            ("saturation", self.saturation <= 200),
            ("vibrance", self.vibrance <= 100),
            ("split_tone", self.split_tone <= 100),
            ("glow", self.glow <= 100),
            ("lut_strength", self.lut_strength <= 100),
        ];
        checks
            .into_iter()
            .find(|(_, is_valid)| !is_valid)
            .map(|(name, _)| name)
    }
}

/// Everything that decides the colours of a picture. Paths are written as in the project.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Grade {
    /// Table converting the camera's log colours to normal ones.
    pub camera: Option<PathBuf>,
    /// Table of the look.
    pub lut: Option<PathBuf>,
    /// Colour choices.
    pub look: Look,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_tables_are_recognised_by_their_name() {
        for (name, expected) in [
            ("DJI Mini 5 Pro D-Log M to Rec.709 LUT", true),
            ("SLog3_Cine", true),
            ("LogC4 film", true),
            ("Teal and Orange", false),
            ("Analog film", false),
        ] {
            assert_eq!(LutId(name.into()).seems_made_for_log(), expected, "{name}");
        }
    }

    #[test]
    fn an_adjusted_preset_is_no_longer_that_preset() {
        assert_eq!(Look::default().preset().unwrap().name, "Natural");
        let adjusted = Look {
            glow: 10,
            ..Look::default()
        };
        assert_eq!(adjusted.preset(), None);
    }
}
