//! Renders a timeline: each clip becomes a lossless temporary file, then the clips are joined.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use rushes_domain::{Clip, FrameRate, Media, Project, Shot, Timeline, TimelineId};
use thiserror::Error;

use crate::{
    MediaError,
    ffmpeg::{file_argument, run},
    probe,
};

/// What to render and where.
#[derive(Debug, Clone, Copy)]
pub struct RenderRequest<'a> {
    /// Project to render from.
    pub project: &'a Project,
    /// Folder that relative paths of the project start from.
    pub base: &'a Path,
    /// Timeline to render.
    pub timeline: &'a TimelineId,
    /// File to create. It must not exist yet.
    pub output: &'a Path,
    /// Shrinks the video so that its longest side has at most this many pixels.
    pub max_side: Option<u32>,
}

/// Why a timeline could not be rendered.
#[derive(Debug, Error)]
pub enum RenderError {
    /// The timeline is not in the project.
    #[error("unknown timeline `{}`", .0.0)]
    UnknownTimeline(TimelineId),
    /// The timeline has no clips.
    #[error("timeline `{}` is empty", .0.0)]
    EmptyTimeline(TimelineId),
    /// Nothing is ever overwritten.
    #[error("{} already exists", .0.display())]
    OutputExists(PathBuf),
    /// The file differs from what the project says.
    #[error("{} is not the video described in the project", .0.display())]
    MediaChanged(PathBuf),
    /// FFmpeg produced another length than asked.
    #[error("{what} has {actual} frames instead of {expected}")]
    WrongLength {
        /// Faulty result.
        what: String,
        /// Requested length.
        expected: u64,
        /// Length obtained.
        actual: u64,
    },
    /// A value is too large to be computed.
    #[error("a time or a size in the project is too large")]
    TooLarge,
    /// A temporary or output file could not be handled.
    #[error("cannot write the video")]
    Io(#[from] io::Error),
    /// FFmpeg failed.
    #[error(transparent)]
    Media(#[from] MediaError),
}

/// Output format shared by every step.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Format {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rate: FrameRate,
}

/// Renders a timeline to an H.264 file, calling `progress` with the clips done and their number.
///
/// # Errors
/// Returns [`RenderError`]; the output file is then not created.
pub fn render(
    request: &RenderRequest<'_>,
    mut progress: impl FnMut(usize, usize),
) -> Result<(), RenderError> {
    let project = request.project.data();
    let timeline = project
        .timelines
        .get(request.timeline)
        .ok_or_else(|| RenderError::UnknownTimeline(request.timeline.clone()))?;
    if timeline.clips.is_empty() {
        return Err(RenderError::EmptyTimeline(request.timeline.clone()));
    }
    let output = std::path::absolute(request.output)?;
    if output.try_exists()? {
        return Err(RenderError::OutputExists(output));
    }
    let base = std::path::absolute(request.base)?;
    let format = format(timeline, request.max_side)?;
    // Next to the output: same disk, so the final rename is instant. Deleted when it is dropped.
    let folder = output.parent().unwrap_or(&base);
    let work = tempfile::Builder::new()
        .prefix(".rushes-")
        .tempdir_in(folder)?;

    let sources = clip_sources(request.project, timeline)?;
    check_media(&base, &sources)?;
    let total = sources.len();
    for (index, source) in sources.iter().enumerate() {
        progress(index, total);
        render_clip(
            work.path(),
            &base,
            source,
            format,
            &clip_name(index),
            &FINAL,
        )?;
    }
    progress(total, total);

    let clips: Vec<_> = (0..total).map(clip_name).collect();
    let music = music(request.project, &base);
    join(work.path(), timeline, format, &clips, music, JOINED, &FINAL)?;
    let joined = work.path().join(JOINED);
    if output.try_exists()? {
        return Err(RenderError::OutputExists(output));
    }
    fs::rename(joined, output)?;
    Ok(())
}

/// FFmpeg settings that trade speed for quality.
pub(crate) struct Encoding {
    clip: &'static [&'static str],
    video: &'static [&'static str],
}

const FINAL: Encoding = Encoding {
    clip: &["-c:v", "ffv1"],
    video: &["-c:v", "libx264", "-preset", "fast", "-crf", "18"],
};

/// Quick to write and to read. A key picture every half second makes seeking fast.
pub(crate) const PREVIEW: Encoding = Encoding {
    clip: &[
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-crf",
        "14",
        "-pix_fmt",
        "yuv420p",
    ],
    video: &[
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-crf",
        "20",
        "-g",
        "30",
    ],
};

/// Music file and the position it starts from.
pub(crate) fn music(project: &Project, base: &Path) -> Option<(PathBuf, u64)> {
    let music = project.data().music.as_ref()?;
    Some((base.join(&music.path), music.start_nanos))
}

const JOINED: &str = "joined.mp4";
pub(crate) const LUT: &str = "lut.cube";
/// Loud tracks exceed full scale once decoded, which crackles. Silence fills a track that is short.
const AUDIO: &str = "alimiter=limit=0.89:level=false,apad";

/// A clip with the shot and the source video it shows.
pub(crate) struct ClipSource<'a> {
    pub(crate) clip: &'a Clip,
    pub(crate) shot: &'a Shot,
    pub(crate) media: &'a Media,
}

pub(crate) fn clip_sources<'a>(
    project: &'a Project,
    timeline: &'a Timeline,
) -> Result<Vec<ClipSource<'a>>, RenderError> {
    let data = project.data();
    timeline
        .clips
        .iter()
        .map(|clip| {
            let shot = data.shots.get(&clip.shot)?;
            let media = data.media.get(&shot.media)?;
            Some(ClipSource { clip, shot, media })
        })
        .collect::<Option<_>>()
        // A checked project has no missing shot or media.
        .ok_or(RenderError::TooLarge)
}

pub(crate) fn check_media(base: &Path, sources: &[ClipSource<'_>]) -> Result<(), RenderError> {
    let mut checked: Vec<&Media> = Vec::new();
    for source in sources {
        if checked.contains(&source.media) {
            continue;
        }
        let path = base.join(&source.media.path);
        let info = probe(&path)?;
        if (info.rate, info.frames) != (source.media.rate, source.media.frames) {
            return Err(RenderError::MediaChanged(path));
        }
        checked.push(source.media);
    }
    Ok(())
}

pub(crate) fn format(timeline: &Timeline, max_side: Option<u32>) -> Result<Format, RenderError> {
    let longest = timeline.width.max(timeline.height);
    let target = max_side.unwrap_or(longest).min(longest);
    // Scales a side and rounds it down to an even number, as encoders require.
    let scale = |side: u32| {
        let scaled = u64::from(side)
            .checked_mul(u64::from(target))?
            .checked_div(u64::from(longest))?;
        let even = scaled.checked_sub(scaled.checked_rem(2)?)?;
        u32::try_from(even.max(2)).ok()
    };
    match (scale(timeline.width), scale(timeline.height)) {
        (Some(width), Some(height)) => Ok(Format {
            width,
            height,
            rate: timeline.rate,
        }),
        _ => Err(RenderError::TooLarge),
    }
}

/// Seconds with nine decimals, computed without floating-point numbers.
pub(crate) fn seconds(nanos: u64) -> String {
    let duration = std::time::Duration::from_nanos(nanos);
    format!("{}.{:09}", duration.as_secs(), duration.subsec_nanos())
}

/// Position just before `frame`, so that seeking lands on it and never on the next one.
pub(crate) fn seek_position(rate: FrameRate, frame: u64) -> Option<u64> {
    let start = rate.start_of(frame)?;
    let half_frame = rate.start_of(1)?.checked_div(2)?;
    Some(start.saturating_sub(half_frame))
}

fn clip_name(index: usize) -> String {
    format!("clip-{index}.nut")
}

pub(crate) fn render_clip(
    work: &Path,
    base: &Path,
    source: &ClipSource<'_>,
    format: Format,
    name: &str,
    encoding: &Encoding,
) -> Result<(), RenderError> {
    let ClipSource { clip, shot, media } = source;
    let seek = seek_position(media.rate, shot.start).ok_or(RenderError::TooLarge)?;
    let length = shot
        .end
        .checked_sub(shot.start)
        .ok_or(RenderError::TooLarge)?;
    if let Some(lut) = &media.lut {
        // A fixed name in the working folder avoids escaping the path inside the filter.
        fs::copy(base.join(lut), work.join(LUT))?;
    }
    // Without a limit, FFmpeg decodes the source to its end. The filter does the exact cut.
    let limit = length
        .checked_add(2)
        .and_then(|frames| media.rate.start_of(frames))
        .ok_or(RenderError::TooLarge)?;
    let filter = clip_filter(length, clip.frames, format, media.lut.is_some())
        .ok_or(RenderError::TooLarge)?;

    let mut arguments = strings(&[
        "-y",
        "-v",
        "error",
        "-hwaccel",
        "auto",
        "-ss",
        &seconds(seek),
        "-t",
        &seconds(limit),
        "-i",
    ]);
    arguments.push(file_argument(&base.join(&media.path)));
    arguments.extend(strings(&["-map", "0:v:0", "-vf", &filter, "-an"]));
    arguments.extend(strings(encoding.clip));
    arguments.push(name.into());
    run("ffmpeg", work, arguments)?;
    expect_frames(
        &format!("shot `{}`", clip.shot.0),
        &work.join(name),
        clip.frames,
    )
}

/// Shows `length` source frames during `frames` output frames, then fits them to the format.
///
/// Output frame `k` shows source frame `floor(k * length / frames)`. The source is stamped so that
/// one output frame lasts one second: every value is then a whole number and nothing drifts.
fn clip_filter(length: u64, frames: u64, format: Format, lut: bool) -> Option<String> {
    let Format {
        width,
        height,
        rate,
    } = format;
    let time_base = time_base(rate);
    // The last source frame may have to be held; more missing frames than that are an error.
    let hold = frames.div_ceil(length).checked_add(1)?;
    let colours = if lut {
        format!("format=gbrp10le,lut3d={LUT}:interp=tetrahedral,")
    } else {
        String::new()
    };
    Some(format!(
        "trim=end_frame={length},settb=1/{length},setpts=N*{frames},fps=1:round=up,\
         tpad=stop={hold}:stop_mode=clone,trim=end_frame={frames},\
         settb={time_base},setpts=N,fps={}/{},\
         scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},\
         setsar=1,{colours}scale=out_color_matrix=bt709:out_range=tv,format=yuv420p10le",
        rate.numerator(),
        rate.denominator(),
    ))
}

fn time_base(rate: FrameRate) -> String {
    format!("{}/{}", rate.denominator(), rate.numerator())
}

pub(crate) fn join(
    work: &Path,
    timeline: &Timeline,
    format: Format,
    clips: &[String],
    music: Option<(PathBuf, u64)>,
    output: &str,
    encoding: &Encoding,
) -> Result<(), RenderError> {
    let length = timeline
        .rate
        .start_of(timeline.frames())
        .ok_or(RenderError::TooLarge)?;
    let mut arguments = strings(&["-y", "-v", "error"]);
    for clip in clips {
        arguments.extend(strings(&["-i", clip]));
    }
    let has_music = music.is_some();
    if let Some((path, start)) = music {
        arguments.extend(strings(&["-ss", &seconds(start), "-i"]));
        arguments.push(file_argument(&path));
    }
    let filter = join_filter(timeline, format).ok_or(RenderError::TooLarge)?;
    arguments.extend(strings(&["-filter_complex", &filter, "-map", "[video]"]));
    if has_music {
        let track = format!("{}:a:0", clips.len());
        arguments.extend(strings(&[
            "-map", &track, "-af", AUDIO, "-c:a", "aac", "-b:a", "320k", "-ar", "48000",
        ]));
    }
    arguments.extend(strings(encoding.video));
    arguments.extend(strings(&[
        "-t",
        &seconds(length),
        "-movflags",
        "+faststart",
        output,
    ]));
    run("ffmpeg", work, arguments)?;
    expect_frames("the video", &work.join(output), timeline.frames())
}

/// Chains the clips two by two, with a cut or a dissolve between them.
fn join_filter(timeline: &Timeline, format: Format) -> Option<String> {
    use std::fmt::Write;

    // Temporary files lose their colour labels. Without them, FFmpeg guesses and shifts brightness.
    let labels = "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv";
    let restamp = format!(
        "settb={},setpts=N,fps={}/{}",
        time_base(format.rate),
        format.rate.numerator(),
        format.rate.denominator()
    );
    let mut filter = String::new();
    let mut previous = String::new();
    for (index, (start, clip)) in timeline.placed_clips().enumerate() {
        write!(filter, "[{index}:v]{labels},{restamp}[clip{index}];").ok()?;
        if index == 0 {
            previous.push_str("clip0");
            continue;
        }
        if clip.dissolve == 0 {
            write!(filter, "[{previous}][clip{index}]concat=n=2:v=1").ok()?;
        } else {
            write!(
                filter,
                "[{previous}][clip{index}]xfade=duration={}:offset={}",
                seconds(format.rate.start_of(clip.dissolve)?),
                seconds(format.rate.start_of(start)?),
            )
            .ok()?;
        }
        write!(filter, ",{restamp}[joined{index}];").ok()?;
        previous = format!("joined{index}");
    }
    write!(filter, "[{previous}]format=yuv420p[video]").ok()?;
    Some(filter)
}

fn expect_frames(what: &str, path: &Path, expected: u64) -> Result<(), RenderError> {
    let mut arguments = strings(&[
        "-v",
        "error",
        "-count_packets",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=nb_read_packets",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ]);
    arguments.push(file_argument(path));
    let output = run("ffprobe", Path::new("."), arguments)?;
    let actual = String::from_utf8_lossy(&output)
        .trim()
        .parse()
        .map_err(|_| MediaError::Unreadable(format!("no frame count for {what}")))?;
    if actual == expected {
        Ok(())
    } else {
        Err(RenderError::WrongLength {
            what: what.to_owned(),
            expected,
            actual,
        })
    }
}

pub(crate) fn strings(arguments: &[&str]) -> Vec<OsString> {
    arguments.iter().map(OsString::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timeline(width: u32, height: u32) -> Timeline {
        Timeline {
            width,
            height,
            rate: FrameRate::new(60, 1).unwrap(),
            clips: Vec::new(),
        }
    }

    #[test]
    fn max_side_keeps_the_shape_and_even_sizes() {
        for ((width, height), max_side, expected) in [
            ((3840, 2160), None, (3840, 2160)),
            ((3840, 2160), Some(1920), (1920, 1080)),
            ((2160, 3840), Some(1280), (720, 1280)),
            ((3840, 2160), Some(1000), (1000, 562)),
            ((640, 360), Some(1920), (640, 360)),
            ((640, 360), Some(0), (2, 2)),
        ] {
            let format = format(&timeline(width, height), max_side).unwrap();

            assert_eq!((format.width, format.height), expected);
        }
    }

    #[test]
    fn seconds_are_exact() {
        assert_eq!(seconds(63_650_000_001), "63.650000001");
    }
}
