//! Pure editing model of rushes. This crate performs no I/O and depends on no other workspace crate.

mod project;
mod time;

pub use project::{
    Clip, FORMAT, Media, MediaId, Music, Project, ProjectData, ProjectError, Shot, ShotId,
    Timeline, TimelineId,
};
pub use time::{FrameRate, FrameRateError};
