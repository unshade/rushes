//! Colours of a shot.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Name of a colour table (LUT) inside a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LutId(pub String);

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
    /// Strength of the colours, from 0 (grey) to 200; 100 changes nothing.
    pub saturation: u8,
    /// Colour table giving a style, besides the one that converts the camera's log colours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lut: Option<LutId>,
    /// Share of the table in the result, from 0 to 100.
    pub lut_strength: u8,
    /// Whether the table expects log colours. It then takes the place of the camera's table.
    pub lut_on_log: bool,
    /// Dreamy style from 0 to 100: soft glow, blue shadows, warm highlights.
    pub fantasy: u8,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            exposure: 0,
            shadows: 0,
            temperature: 0,
            saturation: 100,
            lut: None,
            lut_strength: 100,
            lut_on_log: false,
            fantasy: 0,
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

    /// First setting outside its limits.
    pub(crate) fn invalid_setting(&self) -> Option<&'static str> {
        let checks = [
            ("exposure", (-300..=300).contains(&self.exposure)),
            ("shadows", self.shadows <= 100),
            ("temperature", (-100..=100).contains(&self.temperature)),
            ("saturation", self.saturation <= 200),
            ("lut_strength", self.lut_strength <= 100),
            ("fantasy", self.fantasy <= 100),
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
