//! Reads one picture of a source video.

use std::path::Path;

use rushes_domain::{Grade, Media};

use crate::{
    RenderError,
    ffmpeg::{file_argument, run},
    grade,
    render::{seconds, seek_position, strings},
};

/// Reads source frame `frame` with the colours of `grade`, cropped to `width` x `height`, as rows of red, green, blue bytes.
///
/// # Errors
/// Returns [`RenderError`] when FFmpeg fails or the frame does not exist.
pub fn still(
    base: &Path,
    media: &Media,
    grade: &Grade,
    frame: u64,
    (width, height): (u32, u32),
) -> Result<Vec<u8>, RenderError> {
    let output = ["-f", "rawvideo", "-pix_fmt", "rgb24"];
    let pixels = read(base, media, grade, frame, (width, height), &output)?;
    let expected = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|count| count.checked_mul(3))
        .ok_or(RenderError::TooLarge)?;
    let actual = u64::try_from(pixels.len()).map_err(|_| RenderError::TooLarge)?;
    if actual != expected {
        return Err(wrong_length(frame, expected, actual));
    }
    Ok(pixels)
}

/// Same as [`still`], as a JPEG file.
///
/// # Errors
/// Returns [`RenderError`] when FFmpeg fails or the frame does not exist.
pub fn still_jpeg(
    base: &Path,
    media: &Media,
    grade: &Grade,
    frame: u64,
    size: (u32, u32),
) -> Result<Vec<u8>, RenderError> {
    let output = [
        "-f",
        "image2pipe",
        "-c:v",
        "mjpeg",
        "-q:v",
        "4",
        "-pix_fmt",
        "yuvj420p",
    ];
    let file = read(base, media, grade, frame, size, &output)?;
    if file.is_empty() {
        return Err(wrong_length(frame, 1, 0));
    }
    Ok(file)
}

fn wrong_length(frame: u64, expected: u64, actual: u64) -> RenderError {
    RenderError::WrongLength {
        what: format!("the picture of frame {frame}, in bytes,"),
        expected,
        actual,
    }
}

fn read(
    base: &Path,
    media: &Media,
    grade: &Grade,
    frame: u64,
    (width, height): (u32, u32),
    output: &[&str],
) -> Result<Vec<u8>, RenderError> {
    let base = std::path::absolute(base)?;
    let work = tempfile::tempdir()?;
    let seek = seek_position(media.rate, frame).ok_or(RenderError::TooLarge)?;
    let mut filter = format!(
        "scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},\
         format=gbrp10le"
    );
    if let Some(colours) = grade::filters(grade, &base, work.path(), (width, height))? {
        filter.push(',');
        filter.push_str(&colours);
    }
    let mut arguments = strings(&["-v", "error", "-ss", &seconds(seek), "-i"]);
    arguments.push(file_argument(&base.join(&media.path)));
    arguments.extend(strings(&[
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-vf",
        &filter,
    ]));
    arguments.extend(strings(output));
    arguments.push("-".into());
    Ok(run("ffmpeg", work.path(), arguments)?)
}
