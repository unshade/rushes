//! Reads the properties of a video file.

use std::path::Path;

use rushes_domain::FrameRate;
use serde::Deserialize;

use crate::{
    MediaError,
    ffmpeg::{file_argument, run},
};

/// What the editor needs to know about a video file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoInfo {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Average frame rate.
    pub rate: FrameRate,
    /// Number of frames.
    pub frames: u64,
}

#[derive(Deserialize)]
struct Output {
    streams: Vec<Stream>,
}

#[derive(Deserialize)]
struct Stream {
    width: u32,
    height: u32,
    avg_frame_rate: String,
    nb_frames: Option<String>,
}

/// Reads the first video stream of `path`.
///
/// # Errors
/// Returns [`MediaError`] when FFmpeg cannot read the file or does not know its length or rate.
pub fn probe(path: &Path) -> Result<VideoInfo, MediaError> {
    let mut arguments: Vec<_> = [
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height,avg_frame_rate,nb_frames",
        "-of",
        "json",
    ]
    .map(Into::into)
    .into();
    arguments.push(file_argument(path));
    parse(&run("ffprobe", Path::new("."), arguments)?)
}

fn parse(json: &[u8]) -> Result<VideoInfo, MediaError> {
    let unreadable = |reason: &str| MediaError::Unreadable(reason.to_owned());
    let output: Output =
        serde_json::from_slice(json).map_err(|error| unreadable(&error.to_string()))?;
    let stream = output
        .streams
        .first()
        .ok_or_else(|| unreadable("the file contains no video"))?;
    let rate = parse_rate(&stream.avg_frame_rate).ok_or_else(|| unreadable("no frame rate"))?;
    let frames = stream
        .nb_frames
        .as_deref()
        .and_then(|frames| frames.parse().ok())
        .ok_or_else(|| unreadable("the file does not state its number of frames"))?;
    Ok(VideoInfo {
        width: stream.width,
        height: stream.height,
        rate,
        frames,
    })
}

fn parse_rate(text: &str) -> Option<FrameRate> {
    let (numerator, denominator) = text.split_once('/')?;
    FrameRate::new(numerator.parse().ok()?, denominator.parse().ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_ffprobe_prints() {
        let json = br#"{"programs":[],"streams":[{"width":3840,"height":2160,
            "avg_frame_rate":"60000/1001","nb_frames":"25184"}]}"#;

        let info = parse(json).unwrap();

        assert_eq!(
            info,
            VideoInfo {
                width: 3840,
                height: 2160,
                rate: FrameRate::new(60_000, 1001).unwrap(),
                frames: 25_184,
            }
        );
    }

    #[test]
    fn explains_what_is_missing() {
        for (json, reason) in [
            (r#"{"streams":[]}"#, "no video"),
            (
                r#"{"streams":[{"width":2,"height":2,"avg_frame_rate":"0/0"}]}"#,
                "no frame rate",
            ),
            (
                r#"{"streams":[{"width":2,"height":2,"avg_frame_rate":"25/1"}]}"#,
                "number of frames",
            ),
            ("nonsense", "expected"),
        ] {
            let error = parse(json.as_bytes()).unwrap_err().to_string();

            assert!(error.contains(reason), "{error}");
        }
    }
}
