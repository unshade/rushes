//! Exact frame timing.
//!
//! Camera rates such as 59.94 fps are really 60000/1001. Storing them as floating-point numbers
//! makes cuts drift, so rates are fractions and every conversion uses integers.

use serde::{Deserialize, Serialize};
use thiserror::Error;

const NANOS_PER_SECOND: u128 = 1_000_000_000;
const MAX_FPS: u32 = 1000;

/// A frame rate stored as an exact, reduced fraction, in frames per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawFrameRate")]
pub struct FrameRate {
    numerator: u32,
    denominator: u32,
}

/// What a file contains before [`FrameRate::new`] has checked it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFrameRate {
    numerator: u32,
    denominator: u32,
}

impl TryFrom<RawFrameRate> for FrameRate {
    type Error = FrameRateError;

    fn try_from(raw: RawFrameRate) -> Result<Self, Self::Error> {
        Self::new(raw.numerator, raw.denominator)
    }
}

/// Why a [`FrameRate`] was rejected.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FrameRateError {
    /// The numerator or the denominator is zero.
    #[error("frame rate {numerator}/{denominator} must not contain a zero")]
    Zero {
        /// Rejected numerator.
        numerator: u32,
        /// Rejected denominator.
        denominator: u32,
    },
    /// The rate is above the supported maximum of 1000 fps.
    #[error("frame rate {numerator}/{denominator} is above {MAX_FPS} fps")]
    TooHigh {
        /// Rejected numerator.
        numerator: u32,
        /// Rejected denominator.
        denominator: u32,
    },
}

impl FrameRate {
    /// Creates a rate of `numerator / denominator` frames per second.
    ///
    /// # Errors
    /// Returns [`FrameRateError`] when either part is zero or the rate exceeds 1000 fps.
    pub fn new(numerator: u32, denominator: u32) -> Result<Self, FrameRateError> {
        if numerator == 0 || denominator == 0 {
            return Err(FrameRateError::Zero {
                numerator,
                denominator,
            });
        }
        if numerator > denominator.saturating_mul(MAX_FPS) {
            return Err(FrameRateError::TooHigh {
                numerator,
                denominator,
            });
        }
        let divisor = greatest_common_divisor(numerator, denominator);
        Ok(Self {
            numerator: numerator.checked_div(divisor).unwrap_or(numerator),
            denominator: denominator.checked_div(divisor).unwrap_or(denominator),
        })
    }

    /// Top of the reduced fraction.
    #[must_use]
    pub fn numerator(self) -> u32 {
        self.numerator
    }

    /// Bottom of the reduced fraction.
    #[must_use]
    pub fn denominator(self) -> u32 {
        self.denominator
    }

    /// First whole nanosecond at which `frame` is on screen, or `None` if it does not fit in a `u64`.
    #[must_use]
    pub fn start_of(self, frame: u64) -> Option<u64> {
        let nanos = u128::from(frame)
            .checked_mul(u128::from(self.denominator))?
            .checked_mul(NANOS_PER_SECOND)?
            .checked_next_multiple_of(u128::from(self.numerator))?
            .checked_div(u128::from(self.numerator))?;
        u64::try_from(nanos).ok()
    }

    /// Index of the frame on screen at `nanos`, or `None` if it does not fit in a `u64`.
    #[must_use]
    pub fn frame_at(self, nanos: u64) -> Option<u64> {
        let ticks_per_frame = u128::from(self.denominator).checked_mul(NANOS_PER_SECOND)?;
        let frame = u128::from(nanos)
            .checked_mul(u128::from(self.numerator))?
            .checked_div(ticks_per_frame)?;
        u64::try_from(frame).ok()
    }

    /// Frame that starts closest to `nanos`, or `None` if it does not fit in a `u64`.
    ///
    /// Unlike [`frame_at`](Self::frame_at), it finds a frame again from its rounded start time.
    #[must_use]
    pub fn nearest_frame(self, nanos: u64) -> Option<u64> {
        let frame = self.frame_at(nanos)?;
        let next = frame.checked_add(1)?;
        let since = nanos.saturating_sub(self.start_of(frame)?);
        let until = self.start_of(next)?.saturating_sub(nanos);
        Some(if until < since { next } else { frame })
    }
}

fn greatest_common_divisor(a: u32, b: u32) -> u32 {
    match a.checked_rem(b) {
        None => a,
        Some(rest) => greatest_common_divisor(b, rest),
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn new_rejects_a_zero_part() {
        for (numerator, denominator) in [(0, 1), (60, 0), (0, 0)] {
            let error = FrameRate::new(numerator, denominator).unwrap_err();

            assert_eq!(
                error,
                FrameRateError::Zero {
                    numerator,
                    denominator
                }
            );
        }
    }

    #[test]
    fn new_accepts_1000_fps_and_rejects_more() {
        assert!(FrameRate::new(1000, 1).is_ok());
        assert_eq!(
            FrameRate::new(1001, 1).unwrap_err(),
            FrameRateError::TooHigh {
                numerator: 1001,
                denominator: 1
            }
        );
    }

    #[test]
    fn camera_rate_does_not_drift_over_1001_seconds() {
        let rate = FrameRate::new(60_000, 1001).unwrap();

        assert_eq!(rate.start_of(60_000), Some(1_001_000_000_000));
    }

    #[test]
    fn equal_rates_are_equal_however_they_are_written() {
        assert_eq!(FrameRate::new(120, 2), FrameRate::new(60, 1));
    }

    #[test]
    fn a_file_cannot_contain_an_invalid_rate() {
        let result: Result<FrameRate, _> =
            serde_json::from_str(r#"{"numerator":60,"denominator":0}"#);

        assert!(result.unwrap_err().to_string().contains("zero"));
    }

    #[test]
    fn start_of_reports_overflow() {
        let rate = FrameRate::new(1, 1).unwrap();

        assert_eq!(rate.start_of(u64::MAX), None);
    }

    proptest! {
        #[test]
        fn a_frame_starts_inside_itself(
            frame in 0_u64..10_000_000,
            denominator in 1_u32..=1001,
            fps in 1_u32..=1000,
        ) {
            let rate = FrameRate::new(fps.saturating_mul(denominator), denominator).unwrap();
            let start = rate.start_of(frame).unwrap();

            prop_assert_eq!(rate.frame_at(start), Some(frame));
            if let Some(before) = start.checked_sub(1) {
                prop_assert_eq!(rate.frame_at(before), frame.checked_sub(1));
            }
        }
    }

    proptest! {
        #[test]
        fn a_time_in_milliseconds_leads_back_to_its_frame(
            fps in 1_u32..=240,
            is_ntsc: bool,
            frame in 0_u64..10_000_000,
        ) {
            let rate = if is_ntsc {
                FrameRate::new(fps.saturating_mul(1000), 1001).unwrap()
            } else {
                FrameRate::new(fps, 1).unwrap()
            };
            let start = rate.start_of(frame).unwrap();
            let milliseconds = start.saturating_add(500_000) / 1_000_000;

            let rounded = milliseconds.saturating_mul(1_000_000);
            prop_assert_eq!(rate.nearest_frame(rounded), Some(frame));
        }
    }
}
