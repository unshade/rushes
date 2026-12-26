//! Conversions between timeline frames and screen positions.

use eframe::egui::{Rangef, lerp, remap_clamp};

/// Screen position of `frame` on a strip that shows `total` frames.
pub(crate) fn position(frame: u64, total: u64, strip: Rangef) -> f32 {
    // Goes through 0..=65535, which `f32` represents exactly.
    let step = u128::from(frame.min(total))
        .checked_mul(u128::from(u16::MAX))
        .and_then(|scaled| scaled.checked_div(u128::from(total)))
        .and_then(|step| u16::try_from(step).ok())
        .unwrap_or(0);
    lerp(strip.min..=strip.max, f32::from(step) / f32::from(u16::MAX))
}

/// Frame under the screen position `x`, always inside the timeline.
pub(crate) fn frame_at(x: f32, total: u64, strip: Rangef) -> u64 {
    let step = remap_clamp(x, strip.min..=strip.max, 0.0..=f32::from(u16::MAX));
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the value is clamped to 0..=65535, and `as` turns NaN into 0"
    )]
    let step = step.round() as u16;
    u128::from(step)
        .checked_mul(u128::from(total))
        .and_then(|scaled| scaled.checked_div(u128::from(u16::MAX)))
        .and_then(|frame| u64::try_from(frame).ok())
        .unwrap_or(0)
        .min(total.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRIP: Rangef = Rangef {
        min: 100.0,
        max: 1100.0,
    };

    #[test]
    fn positions_stay_on_the_strip() {
        for (frame, total, expected) in [
            (0, 3600, 100.0),
            (3600, 3600, 1100.0),
            (9999, 3600, 1100.0),
            (0, 0, 100.0),
        ] {
            assert!((position(frame, total, STRIP) - expected).abs() < 0.1);
        }
    }

    #[test]
    fn frames_stay_in_the_timeline() {
        for (x, expected) in [(-50.0, 0), (100.0, 0), (9999.0, 3599), (f32::NAN, 0)] {
            assert_eq!(frame_at(x, 3600, STRIP), expected);
        }
        assert_eq!(frame_at(500.0, 0, STRIP), 0);
    }

    #[test]
    fn a_position_leads_back_to_its_frame() {
        for frame in [1, 899, 1800, 3000] {
            let found = frame_at(position(frame, 3600, STRIP), 3600, STRIP);

            assert!(found.abs_diff(frame) <= 1, "{frame} became {found}");
        }
    }
}
