//! Plays the preview of a timeline with its sound. Nothing here waits: slow work has its own thread.

mod clock;
mod playing;
mod preparation;
mod sound;

use std::path::PathBuf;

use rushes_domain::{Project, TimelineId};

pub use playing::Picture;
use playing::Playing;
use preparation::Preparation;

/// Progress of the preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Clips are being made. Those ready can already be played.
    Preparing {
        /// Clips ready.
        done: usize,
        /// Number of clips, or 0 while it is unknown.
        total: usize,
    },
    /// The whole timeline can be played.
    Ready,
    /// The preview cannot be made, for this reason.
    Failed(String),
}

/// Prepares and plays previews.
pub struct Player {
    preparation: Preparation,
    playing: Option<Playing>,
}

impl Player {
    /// Creates a player for a project whose relative paths start from `base`.
    ///
    /// Previews are kept in `cache`, a folder reserved for this project.
    #[must_use]
    pub fn new(base: PathBuf, cache: PathBuf) -> Self {
        Self {
            preparation: Preparation::new(base, cache),
            playing: None,
        }
    }

    /// Starts making the preview of `timeline`, abandoning any other.
    pub fn prepare(&mut self, project: &Project, timeline: &TimelineId) {
        self.playing = None;
        self.preparation.start(project.clone(), timeline.clone());
    }

    /// Progress of the preview asked for last.
    pub fn status(&mut self) -> Status {
        self.preparation.status()
    }

    /// Tells which frame the user is looking at, so that its clip is made first.
    pub fn look_at(&mut self, frame: u64) {
        self.preparation.look_at(frame);
    }

    /// Whether playback can start from `frame`.
    pub fn can_play(&mut self, frame: u64) -> bool {
        self.preparation.playable_at(frame).is_some()
    }

    /// Plays from frame `from`, up to the end or the first clip that is not ready.
    ///
    /// # Errors
    /// Returns an explanation when playback cannot start.
    pub fn play(&mut self, from: u64) -> Result<(), String> {
        // The previous sound must stop before the next one starts.
        self.playing = None;
        let preview = self
            .preparation
            .playable_at(from)
            .ok_or("this clip is not ready yet")?;
        self.playing = Some(Playing::start(preview, from)?);
        Ok(())
    }

    /// Stops playing.
    pub fn pause(&mut self) {
        self.playing = None;
    }

    /// Whether pictures are still to come.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
            .as_ref()
            .is_some_and(|playing| !playing.has_ended())
    }

    /// The picture to show now, if it is a new one.
    pub fn next_picture(&mut self) -> Option<Picture> {
        self.playing.as_mut()?.next_picture()
    }
}
