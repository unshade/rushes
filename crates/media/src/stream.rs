//! Reads the pictures and the sound of a preview one after the other, for playback.

use std::{
    ffi::OsString,
    io::{self, Read},
    process::{Child, ChildStdout, Command, Stdio},
};

use crate::{
    MediaError, Preview, RenderError,
    ffmpeg::file_argument,
    render::{seconds, seek_position, strings},
};

/// Samples per second and per channel given by [`SoundReader`].
pub const SOUND_RATE: u32 = 48_000;
/// Channels given by [`SoundReader`], interleaved.
pub const SOUND_CHANNELS: u16 = 2;

/// An FFmpeg process writing raw data. It is stopped when this value is dropped.
struct Pipe {
    child: Child,
    output: ChildStdout,
}

impl Pipe {
    fn open(preview: &Preview, from: u64, output: &[&str]) -> Result<Self, RenderError> {
        let position = seek_position(preview.rate, from).ok_or(RenderError::TooLarge)?;
        let mut arguments: Vec<OsString> =
            strings(&["-v", "error", "-ss", &seconds(position), "-i"]);
        arguments.push(file_argument(&preview.path));
        arguments.extend(strings(output));
        let start = |source| MediaError::Start {
            program: "ffmpeg",
            source,
        };
        let mut child = Command::new("ffmpeg")
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(start)?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| start(io::Error::other("no output")))?;
        Ok(Self { child, output })
    }

    /// Fills `buffer`, or returns `false` at the end.
    fn fill(&mut self, buffer: &mut [u8]) -> io::Result<bool> {
        match self.output.read_exact(buffer) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
            Err(error) => Err(error),
        }
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        // It may already have ended, which is fine.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Pictures of a preview, in order.
pub struct PictureReader {
    pipe: Pipe,
    bytes: usize,
}

impl PictureReader {
    /// Starts reading at frame `from`.
    ///
    /// # Errors
    /// Returns [`RenderError`] when FFmpeg cannot be started.
    pub fn open(preview: &Preview, from: u64) -> Result<Self, RenderError> {
        let side = |side: u32| usize::try_from(side).map_err(|_| RenderError::TooLarge);
        let bytes = side(preview.size.0)?
            .checked_mul(side(preview.size.1)?)
            .and_then(|pixels| pixels.checked_mul(3))
            .ok_or(RenderError::TooLarge)?;
        // `passthrough`: FFmpeg would otherwise repeat the first picture to fill the half frame before it.
        let output = [
            "-map",
            "0:v:0",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ];
        Ok(Self {
            pipe: Pipe::open(preview, from, &output)?,
            bytes,
        })
    }

    /// Next picture, as rows of red, green, blue bytes. `None` at the end.
    ///
    /// # Errors
    /// Returns an error when the data cannot be read.
    pub fn next_picture(&mut self) -> io::Result<Option<Vec<u8>>> {
        let mut pixels = vec![0; self.bytes];
        Ok(self.pipe.fill(&mut pixels)?.then_some(pixels))
    }
}

/// Sound of a preview, in order.
pub struct SoundReader(Pipe);

impl SoundReader {
    /// Starts reading at frame `from`.
    ///
    /// # Errors
    /// Returns [`RenderError`] when FFmpeg cannot be started.
    pub fn open(preview: &Preview, from: u64) -> Result<Self, RenderError> {
        let rate = SOUND_RATE.to_string();
        let channels = SOUND_CHANNELS.to_string();
        let output = [
            "-map", "0:a:0", "-f", "f32le", "-ar", &rate, "-ac", &channels, "-",
        ];
        Pipe::open(preview, from, &output).map(Self)
    }

    /// Next 1024 samples of each channel. `None` at the end, where a shorter rest is dropped.
    ///
    /// # Errors
    /// Returns an error when the data cannot be read.
    pub fn next_samples(&mut self) -> io::Result<Option<Vec<f32>>> {
        let mut bytes = [0; 1024 * 2 * 4];
        if !self.0.fill(&mut bytes)? {
            return Ok(None);
        }
        let (samples, _) = bytes.as_chunks::<4>();
        Ok(Some(
            samples
                .iter()
                .map(|bytes| f32::from_le_bytes(*bytes))
                .collect(),
        ))
    }
}
