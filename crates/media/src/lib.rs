//! Reads and renders video by running the `ffmpeg` and `ffprobe` programs. Sources are only read.

mod cube;
mod ffmpeg;
mod grade;
mod preview;
mod probe;
mod render;
mod still;
mod stream;

pub use cube::check_lut;
pub use ffmpeg::MediaError;
pub use preview::{Preview, PreviewClip, PreviewRequest, delete_unused, prepare_clip};
pub use probe::{VideoInfo, probe};
pub use render::{RenderError, RenderRequest, render};
pub use still::{still, still_jpeg};
pub use stream::{PictureReader, SOUND_CHANNELS, SOUND_RATE, SoundReader};
