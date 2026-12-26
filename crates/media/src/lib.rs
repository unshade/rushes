//! Reads and renders video by running the `ffmpeg` and `ffprobe` programs. Sources are only read.

mod ffmpeg;
mod probe;
mod render;

pub use ffmpeg::MediaError;
pub use probe::{VideoInfo, probe};
pub use render::{RenderError, RenderRequest, render};
