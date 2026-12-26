//! Reads the pictures and the sound of a preview one after the other, for playback.

use std::{
    ffi::OsString,
    io::{self, Read},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};

use crate::{
    MediaError, Preview, RenderError,
    ffmpeg::file_argument,
    render::{AUDIO, seconds, seek_position, strings},
};

/// Samples per second and per channel given by [`SoundReader`].
pub const SOUND_RATE: u32 = 48_000;
/// Channels given by [`SoundReader`], interleaved.
pub const SOUND_CHANNELS: u16 = 2;

/// The next clip is opened this many frames before its turn, so that it starts without a pause.
const OPEN_AHEAD: u64 = 60;

/// An FFmpeg process writing raw data. It is stopped when this value is dropped.
struct Pipe {
    child: Child,
    output: ChildStdout,
}

impl Pipe {
    fn open(file: &Path, position: u64, output: &[&str]) -> Result<Self, RenderError> {
        let mut arguments: Vec<OsString> =
            strings(&["-v", "error", "-ss", &seconds(position), "-i"]);
        arguments.push(file_argument(file));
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

/// A clip being read.
struct OpenClip {
    index: usize,
    pipe: Pipe,
}

/// Pictures of a preview, in order, with its dissolves.
pub struct PictureReader {
    preview: Preview,
    bytes: usize,
    frame: u64,
    current: Option<OpenClip>,
    /// Previous clip, during a dissolve.
    outgoing: Option<OpenClip>,
    /// Next clip, opened in advance.
    coming: Option<OpenClip>,
}

impl PictureReader {
    /// Gets ready to read from frame `from`.
    ///
    /// # Errors
    /// Returns [`RenderError`] when the pictures are too large.
    pub fn new(preview: &Preview, from: u64) -> Result<Self, RenderError> {
        let side = |side: u32| usize::try_from(side).map_err(|_| RenderError::TooLarge);
        let bytes = side(preview.size.0)?
            .checked_mul(side(preview.size.1)?)
            .and_then(|pixels| pixels.checked_mul(3))
            .ok_or(RenderError::TooLarge)?;
        Ok(Self {
            preview: preview.clone(),
            bytes,
            frame: from,
            current: None,
            outgoing: None,
            coming: None,
        })
    }

    /// Next picture, as rows of red, green, blue bytes.
    ///
    /// Returns `None` at the end, and also on reaching a clip whose file is not ready yet.
    ///
    /// # Errors
    /// Returns an error when a clip cannot be read.
    pub fn next_picture(&mut self) -> Result<Option<Vec<u8>>, RenderError> {
        let Some(index) = self.preview.clip_at(self.frame) else {
            return Ok(None);
        };
        let Some(clip) = self.preview.clips.get(index) else {
            return Ok(None);
        };
        let (dissolve, offset) = (clip.dissolve, self.frame.saturating_sub(clip.start));

        if !is_open(self.current.as_ref(), index) {
            self.outgoing = self.current.take();
            self.current = match self.coming.take() {
                Some(coming) if coming.index == index => Some(coming),
                _ => self.open(index)?,
            };
        }
        self.open_ahead(index)?;
        let Some(mut picture) = read(self.current.as_mut(), self.bytes)? else {
            return Ok(None);
        };

        if offset < dissolve
            && let Some(previous) = index.checked_sub(1)
        {
            if !is_open(self.outgoing.as_ref(), previous) {
                self.outgoing = self.open(previous)?;
            }
            let Some(outgoing) = read(self.outgoing.as_mut(), self.bytes)? else {
                return Ok(None);
            };
            blend(&mut picture, &outgoing, offset, dissolve);
        } else {
            self.outgoing = None;
        }
        self.frame = self.frame.saturating_add(1);
        Ok(Some(picture))
    }

    fn open_ahead(&mut self, index: usize) -> Result<(), RenderError> {
        let Some(next) = index.checked_add(1) else {
            return Ok(());
        };
        let is_near = self
            .preview
            .clips
            .get(next)
            .is_some_and(|clip| clip.start.saturating_sub(self.frame) <= OPEN_AHEAD);
        if is_near && self.coming.is_none() {
            // Not from `self.frame`: the next clip is read from its beginning.
            self.coming = self.open_at(next, 0)?;
        }
        Ok(())
    }

    /// Opens a clip at the current frame, or returns `None` if its file is not ready.
    fn open(&self, index: usize) -> Result<Option<OpenClip>, RenderError> {
        let start = self.preview.clips.get(index).map_or(0, |clip| clip.start);
        self.open_at(index, self.frame.saturating_sub(start))
    }

    fn open_at(&self, index: usize, offset: u64) -> Result<Option<OpenClip>, RenderError> {
        let Some(clip) = self.preview.clips.get(index) else {
            return Ok(None);
        };
        if !clip.path.try_exists()? {
            return Ok(None);
        }
        let position = seek_position(self.preview.rate, offset).ok_or(RenderError::TooLarge)?;
        // `passthrough`: FFmpeg would otherwise repeat the first picture to fill the half frame
        // before it. The matrix is given because small videos are assumed to use an older one.
        let output = [
            "-map",
            "0:v:0",
            "-fps_mode",
            "passthrough",
            "-vf",
            "scale=in_color_matrix=bt709:in_range=tv",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ];
        let pipe = Pipe::open(&clip.path, position, &output)?;
        Ok(Some(OpenClip { index, pipe }))
    }
}

fn is_open(clip: Option<&OpenClip>, index: usize) -> bool {
    clip.is_some_and(|clip| clip.index == index)
}

fn read(clip: Option<&mut OpenClip>, bytes: usize) -> Result<Option<Vec<u8>>, RenderError> {
    let Some(clip) = clip else {
        return Ok(None);
    };
    let mut pixels = vec![0; bytes];
    Ok(clip.pipe.fill(&mut pixels)?.then_some(pixels))
}

/// Dissolves `outgoing` into `picture`, `step` frames after the start of a dissolve of `steps`.
fn blend(picture: &mut [u8], outgoing: &[u8], step: u64, steps: u64) {
    let share = step
        .saturating_mul(256)
        .checked_div(steps)
        .and_then(|share| u32::try_from(share).ok())
        .unwrap_or(256)
        .min(256);
    let rest = 256_u32.saturating_sub(share);
    for (new, old) in picture.iter_mut().zip(outgoing) {
        let mixed = u32::from(*new)
            .saturating_mul(share)
            .saturating_add(u32::from(*old).saturating_mul(rest));
        *new = u8::try_from(mixed >> 8).unwrap_or(u8::MAX);
    }
}

/// Sound of a preview, in order.
pub struct SoundReader(Pipe);

impl SoundReader {
    /// Starts reading at frame `from`. Returns `None` if the preview has no music.
    ///
    /// # Errors
    /// Returns [`RenderError`] when FFmpeg cannot be started.
    pub fn open(preview: &Preview, from: u64) -> Result<Option<Self>, RenderError> {
        let Some((file, start)) = &preview.music else {
            return Ok(None);
        };
        let time = |frame| preview.rate.start_of(frame).ok_or(RenderError::TooLarge);
        let position = start
            .checked_add(time(from)?)
            .ok_or(RenderError::TooLarge)?;
        let rest = seconds(time(preview.frames)?.saturating_sub(time(from)?));
        let rate = SOUND_RATE.to_string();
        let channels = SOUND_CHANNELS.to_string();
        let output = [
            "-map", "0:a:0", "-af", AUDIO, "-t", &rest, "-f", "f32le", "-ar", &rate, "-ac",
            &channels, "-",
        ];
        Pipe::open(file, position, &output).map(|pipe| Some(Self(pipe)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dissolve_goes_from_the_old_picture_to_the_new_one() {
        for (step, expected) in [(0, 200), (5, 150), (10, 100)] {
            let mut picture = [100; 3];

            blend(&mut picture, &[200; 3], step, 10);

            assert_eq!(picture, [expected; 3]);
        }
    }
}
