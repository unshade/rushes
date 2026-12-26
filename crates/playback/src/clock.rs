//! Playing time, driven by the sound because the ear notices gaps before the eye does.

use std::time::{Duration, Instant};

/// Largest accepted gap between the picture and the sound.
const TOLERANCE: Duration = Duration::from_millis(40);

/// Time played. It runs by itself and is corrected when the sound drifts away from it.
pub(crate) struct Clock {
    started: Instant,
    heard: Duration,
}

impl Clock {
    pub(crate) fn start(now: Instant) -> Self {
        Self {
            started: now,
            heard: Duration::ZERO,
        }
    }

    /// Time played at `now`, when `heard` of the sound has been sent to the speakers.
    pub(crate) fn elapsed(&mut self, now: Instant, heard: Duration) -> Duration {
        let elapsed = now.saturating_duration_since(self.started);
        // A sound that does not advance has ended or lost its device: it must not stop the picture.
        let advances = heard > self.heard;
        self.heard = heard;
        if advances && elapsed.abs_diff(heard) > TOLERANCE {
            self.started = now.checked_sub(heard).unwrap_or(self.started);
            return heard;
        }
        elapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    #[test]
    fn small_gaps_are_ignored_so_that_motion_stays_even() {
        let start = Instant::now();
        let mut clock = Clock::start(start);

        assert_eq!(clock.elapsed(start + ms(100), ms(85)), ms(100));
        assert_eq!(clock.elapsed(start + ms(116), ms(106)), ms(116));
    }

    #[test]
    fn a_late_sound_brings_the_picture_back() {
        let start = Instant::now();
        let mut clock = Clock::start(start);

        assert_eq!(clock.elapsed(start + ms(500), ms(300)), ms(300));
        assert_eq!(clock.elapsed(start + ms(516), ms(310)), ms(316));
    }

    #[test]
    fn the_picture_goes_on_without_sound() {
        let start = Instant::now();
        let mut clock = Clock::start(start);
        clock.elapsed(start + ms(100), ms(100));

        assert_eq!(clock.elapsed(start + ms(900), ms(100)), ms(900));
    }
}
