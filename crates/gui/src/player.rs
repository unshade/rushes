//! What the window needs from a video player. The implementation is given by the caller.

use rushes_domain::{Project, TimelineId};

/// Progress of the preview of a timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerStatus {
    /// Clips are being made. Those ready can already be played.
    Preparing {
        /// Clips ready.
        done: usize,
        /// Number of clips, or 0 while it is unknown.
        total: usize,
    },
    /// The whole timeline can be played.
    Ready,
    /// It cannot be played, for this reason.
    Failed(String),
}

/// A picture to show during playback.
#[derive(Debug, Clone)]
pub struct PlayerPicture {
    /// Timeline frame.
    pub frame: u64,
    /// Width and height in pixels.
    pub size: (u32, u32),
    /// Rows of red, green, blue bytes.
    pub pixels: Vec<u8>,
}

/// Plays a timeline. The window calls it while drawing, so no method may wait.
pub trait Player {
    /// Gets a timeline ready, and stops playing.
    fn prepare(&mut self, project: &Project, timeline: &TimelineId);
    /// Progress of the timeline prepared last.
    fn status(&mut self) -> PlayerStatus;
    /// Tells which frame the user is looking at, so that its clip is made first.
    fn look_at(&mut self, frame: u64);
    /// Whether playback can start from a timeline frame.
    fn can_play(&mut self, from: u64) -> bool;
    /// Plays from a timeline frame, up to the end or the first clip that is not ready.
    ///
    /// # Errors
    /// Returns an explanation to show to the user.
    fn play(&mut self, from: u64) -> Result<(), String>;
    /// Stops playing.
    fn pause(&mut self);
    /// Whether pictures are still to come.
    fn is_playing(&self) -> bool;
    /// The picture to show now, if it is a new one.
    fn next_picture(&mut self) -> Option<PlayerPicture>;
}
