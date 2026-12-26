//! Plays the preview of a timeline with its sound. Nothing here waits: slow work has its own thread.

mod clock;
mod playing;
mod preparation;
mod sound;

use std::path::PathBuf;

use rushes_domain::{Project, TimelineId};
use rushes_media::Preview;

pub use playing::Picture;
use playing::Playing;
use preparation::Preparation;

/// Whether the preview can be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The preview is being made.
    Preparing {
        /// Clips ready.
        done: usize,
        /// Number of clips.
        total: usize,
    },
    /// The preview can be played.
    Ready(Preview),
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

    /// State of the preview asked for last.
    pub fn status(&mut self) -> &Status {
        self.preparation.status()
    }

    /// Plays from frame `from`. Does nothing until the preview is ready.
    ///
    /// # Errors
    /// Returns an explanation when the preview cannot be read.
    pub fn play(&mut self, from: u64) -> Result<(), String> {
        if let Status::Ready(preview) = self.preparation.status() {
            // The previous sound must stop before the next one starts.
            self.playing = None;
            self.playing = Some(Playing::start(preview, from)?);
        }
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
