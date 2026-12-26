//! Small versions of the clips of a timeline, for playback.
//!
//! Each clip is a file whose name depends on all it was made from. An edit therefore only makes the
//! clips it changes; dissolves and music are added while playing.

use std::{
    collections::BTreeSet,
    fmt::Write,
    fs, io,
    path::{Path, PathBuf},
    process,
    time::{Duration, UNIX_EPOCH},
};

use rushes_domain::{FrameRate, Project, Timeline, TimelineId};
use sha2::{Digest, Sha256};

use crate::{
    RenderError,
    render::{ClipSource, check_media, clip_sources, format, music, render_clip},
};

/// Longest side of a preview: 480p in 16:9.
const MAX_SIDE: u32 = 854;
/// To be increased when the same input must give another file.
const VERSION: &str = "3";
/// Start of the names of unfinished files.
const PART: &str = "part-";
/// An unfinished file this old was left by a program that was stopped.
const ABANDONED: Duration = Duration::from_hours(24);
/// Quick to write and to read. A key picture every half second makes seeking fast.
const QUICK: &[&str] = &[
    "-c:v",
    "libx264",
    "-preset",
    "ultrafast",
    "-crf",
    "14",
    "-g",
    "30",
    "-pix_fmt",
    "yuv420p",
];

/// What to preview, and where to keep the files.
#[derive(Debug, Clone, Copy)]
pub struct PreviewRequest<'a> {
    /// Project to preview.
    pub project: &'a Project,
    /// Folder that relative paths of the project start from.
    pub base: &'a Path,
    /// Timeline to preview.
    pub timeline: &'a TimelineId,
    /// Folder reserved for the previews of this project. Files no longer needed are deleted.
    pub cache: &'a Path,
}

/// A clip of a [`Preview`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewClip {
    /// Its file, which exists only once it is ready.
    pub path: PathBuf,
    /// First timeline frame.
    pub start: u64,
    /// Number of frames.
    pub frames: u64,
    /// Frames shared with the previous clip.
    pub dissolve: u64,
}

/// Everything needed to play a timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Clips in playing order.
    pub clips: Vec<PreviewClip>,
    /// Width and height in pixels.
    pub size: (u32, u32),
    /// Frame rate, the same as the timeline.
    pub rate: FrameRate,
    /// Number of frames.
    pub frames: u64,
    /// Music file, and the position in nanoseconds it starts from.
    pub music: Option<(PathBuf, u64)>,
}

impl Preview {
    /// Describes the preview of a timeline, without making anything.
    ///
    /// # Errors
    /// Returns [`RenderError`] when the timeline or a source cannot be used.
    pub fn plan(request: &PreviewRequest<'_>) -> Result<Self, RenderError> {
        let timeline = timeline(request)?;
        if timeline.clips.is_empty() {
            return Err(RenderError::EmptyTimeline(request.timeline.clone()));
        }
        let base = std::path::absolute(request.base)?;
        let cache = std::path::absolute(request.cache)?;
        let format = format(timeline, Some(MAX_SIDE))?;
        let clips = clip_names(request.project, &base, timeline)?
            .into_iter()
            .zip(timeline.placed_clips())
            .map(|(name, (start, clip))| PreviewClip {
                path: cache.join(name),
                start,
                frames: clip.frames,
                dissolve: clip.dissolve,
            })
            .collect();
        Ok(Self {
            clips,
            size: (format.width, format.height),
            rate: timeline.rate,
            frames: timeline.frames(),
            music: music(request.project, &base),
        })
    }

    /// Position of the clip on screen at `frame`: the incoming one during a dissolve.
    #[must_use]
    pub fn clip_at(&self, frame: u64) -> Option<usize> {
        let started = self.clips.iter().take_while(|clip| clip.start <= frame);
        (frame < self.frames)
            .then(|| started.count().checked_sub(1))
            .flatten()
    }
}

/// Makes the file of one clip, unless it exists. `worker` must differ between simultaneous calls.
///
/// # Errors
/// Returns [`RenderError`] when the source or the cache cannot be used.
pub fn prepare_clip(
    request: &PreviewRequest<'_>,
    preview: &Preview,
    index: usize,
    worker: usize,
) -> Result<(), RenderError> {
    let timeline = timeline(request)?;
    let sources = clip_sources(request.project, timeline)?;
    let (Some(source), Some(clip)) = (sources.get(index), preview.clips.get(index)) else {
        return Err(RenderError::TooLarge);
    };
    if clip.path.try_exists()? {
        return Ok(());
    }
    let base = std::path::absolute(request.base)?;
    let cache = std::path::absolute(request.cache)?;
    fs::create_dir_all(&cache)?;
    check_media(&base, std::slice::from_ref(source))?;
    // Renamed once complete, so that an interrupted file is never mistaken for a clip.
    // Another window may be preparing the same project.
    let part = format!("{PART}{}-{worker}.mp4", process::id());
    let format = format(timeline, Some(MAX_SIDE))?;
    render_clip(&cache, &base, source, format, &part, QUICK)?;
    fs::rename(cache.join(part), &clip.path)?;
    Ok(())
}

/// Deletes the files that no timeline of the project uses any more.
///
/// # Errors
/// Returns [`RenderError`] when a source or the cache cannot be read.
pub fn delete_unused(request: &PreviewRequest<'_>) -> Result<(), RenderError> {
    if !request.cache.try_exists()? {
        return Ok(());
    }
    let base = std::path::absolute(request.base)?;
    let mut used = BTreeSet::new();
    for timeline in request.project.data().timelines.values() {
        used.extend(clip_names(request.project, &base, timeline)?);
    }
    for entry in fs::read_dir(request.cache)? {
        let entry = entry?;
        let is_unused = entry.file_name().to_str().is_some_and(|name| {
            is_preview_name(name) && !used.contains(name)
                || name.starts_with(PART) && is_abandoned(&entry)
        });
        if is_unused {
            // Windows refuses to delete a file being played; it goes next time.
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(())
}

fn timeline<'a>(request: &PreviewRequest<'a>) -> Result<&'a Timeline, RenderError> {
    request
        .project
        .data()
        .timelines
        .get(request.timeline)
        .ok_or_else(|| RenderError::UnknownTimeline(request.timeline.clone()))
}

fn clip_names(
    project: &Project,
    base: &Path,
    timeline: &Timeline,
) -> Result<Vec<String>, RenderError> {
    let look = format!("{VERSION} {:?}", format(timeline, Some(MAX_SIDE))?);
    clip_sources(project, timeline)?
        .into_iter()
        .map(|source| {
            let ClipSource {
                clip,
                shot,
                media,
                grade,
            } = source;
            let tables = [&grade.camera, &grade.lut];
            let tables = tables.into_iter().flatten();
            let tables = tables
                .map(|table| identity(&base.join(table)))
                .collect::<Result<Vec<_>, _>>()?;
            let name = hash(&[
                look.clone(),
                identity(&base.join(&media.path))?,
                format!("{tables:?} {:?}", grade.look),
                format!("{} {} {}", shot.start, shot.end, clip.frames),
            ])?;
            Ok(format!("{name}.mp4"))
        })
        .collect()
}

/// Changes when a file is replaced, without reading gigabytes.
fn identity(path: &Path) -> Result<String, RenderError> {
    let details = fs::metadata(path)?;
    let modified = details
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    Ok(format!("{} {} {modified}", path.display(), details.len()))
}

fn hash(parts: &[String]) -> Result<String, RenderError> {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update([0]);
    }
    let mut text = String::new();
    for byte in hasher.finalize() {
        write!(text, "{byte:02x}").map_err(io::Error::other)?;
    }
    Ok(text)
}

fn is_abandoned(file: &fs::DirEntry) -> bool {
    file.metadata()
        .and_then(|details| details.modified())
        .is_ok_and(|time| time.elapsed().is_ok_and(|age| age > ABANDONED))
}

/// Only names made by [`hash`] are ever deleted, besides unfinished files.
fn is_preview_name(name: &str) -> bool {
    name.strip_suffix(".mp4")
        // Used by the first version of this cache.
        .or_else(|| name.strip_suffix(".nut"))
        .is_some_and(|stem| stem.len() == 64 && stem.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_preview_files_can_be_deleted() {
        let name = hash(&["a".to_owned()]).unwrap();

        assert!(is_preview_name(&format!("{name}.nut")));
        assert!(is_preview_name(&format!("{name}.mp4")));
        for other in ["holiday.mp4", "part-0.mp4", "part-0.mp4.cube", &name] {
            assert!(!is_preview_name(other), "{other}");
        }
    }

    #[test]
    fn parts_are_not_mixed_up() {
        let parts =
            |parts: &[&str]| hash(&parts.iter().map(ToString::to_string).collect::<Vec<_>>());

        assert_ne!(parts(&["ab", "c"]).unwrap(), parts(&["a", "bc"]).unwrap());
    }
}
