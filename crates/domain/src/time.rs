//! Exact frame timing.
//!
//! Camera rates such as 59.94 fps are really 60000/1001. Storing them as floating-point numbers
//! makes cuts drift, so rates are fractions and every conversion uses integers.

use thiserror::Error;

const NANOS_PER_SECOND: u128 = 1_000_000_000;
const MAX_FPS: u32 = 1000;

/// A frame rate stored as an exact fraction, in frames per second.
#[derive(Debug, Clone, Copy)]
pub struct FrameRate {
    numerator: u32,
    denominator: u32,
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
        if u64::from(numerator) > u64::from(denominator) * u64::from(MAX_FPS) {
            return Err(FrameRateError::TooHigh {
                numerator,
                denominator,
            });
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }

    /// First whole nanosecond at which `frame` is on screen, or `None` if it does not fit in a `u64`.
    #[must_use]
    pub fn start_of(self, frame: u64) -> Option<u64> {
        let nanos = (u128::from(frame) * u128::from(self.denominator) * NANOS_PER_SECOND)
            .div_ceil(u128::from(self.numerator));
        u64::try_from(nanos).ok()
    }

    /// Index of the frame on screen at `nanos`, or `None` if it does not fit in a `u64`.
    #[must_use]
    pub fn frame_at(self, nanos: u64) -> Option<u64> {
        let frame = u128::from(nanos) * u128::from(self.numerator)
            / (u128::from(self.denominator) * NANOS_PER_SECOND);
        u64::try_from(frame).ok()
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
            let rate = FrameRate::new(fps * denominator, denominator).unwrap();
            let start = rate.start_of(frame).unwrap();

            prop_assert_eq!(rate.frame_at(start), Some(frame));
            if let Some(before) = start.checked_sub(1) {
                prop_assert_eq!(rate.frame_at(before), Some(frame - 1));
            }
        }
    }
}
