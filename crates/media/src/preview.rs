//! A small version of a timeline for playback. Clips are kept, so an edit only renders what changed.

use std::{
    collections::BTreeSet,
    fmt::Write,
    fs, io,
    ops::ControlFlow,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use rushes_domain::{FrameRate, Project, Timeline, TimelineId};
use sha2::{Digest, Sha256};

use crate::{
    RenderError,
    render::{ClipSource, PREVIEW, check_media, clip_sources, format, join, music, render_clip},
};

/// Longest side of a preview: 480p in 16:9.
const MAX_SIDE: u32 = 854;
/// To be increased when the same input must give another file.
const VERSION: &str = "1";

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

/// A preview file, ready to be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Video file.
    pub path: PathBuf,
    /// Width and height in pixels.
    pub size: (u32, u32),
    /// Frame rate, the same as the timeline.
    pub rate: FrameRate,
    /// Number of frames.
    pub frames: u64,
    /// Whether it has sound.
    pub has_sound: bool,
}

/// Makes the preview of a timeline, or finds it if nothing changed.
///
/// Calls `progress` with the clips done and their number. Returns `None` if it answers `Break`.
///
/// # Errors
/// Returns [`RenderError`] when a source or the cache cannot be used.
pub fn preview(
    request: &PreviewRequest<'_>,
    mut progress: impl FnMut(usize, usize) -> ControlFlow<()>,
) -> Result<Option<Preview>, RenderError> {
    let timeline = request
        .project
        .data()
        .timelines
        .get(request.timeline)
        .ok_or_else(|| RenderError::UnknownTimeline(request.timeline.clone()))?;
    if timeline.clips.is_empty() {
        return Err(RenderError::EmptyTimeline(request.timeline.clone()));
    }
    let base = std::path::absolute(request.base)?;
    let cache = std::path::absolute(request.cache)?;
    fs::create_dir_all(&cache)?;
    let format = format(timeline, Some(MAX_SIDE))?;
    let sources = clip_sources(request.project, timeline)?;
    let names = Names::new(request.project, &base, timeline)?;

    let path = cache.join(&names.video);
    if !path.try_exists()? {
        let total = sources.len();
        for (index, (source, name)) in sources.iter().zip(&names.clips).enumerate() {
            if progress(index, total).is_break() {
                return Ok(None);
            }
            if !cache.join(name).try_exists()? {
                check_media(&base, std::slice::from_ref(source))?;
                // Renamed once complete, so that an interrupted file is never mistaken for a clip.
                render_clip(&cache, &base, source, format, "part.nut", &PREVIEW)?;
                fs::rename(cache.join("part.nut"), cache.join(name))?;
            }
        }
        if progress(total, total).is_break() {
            return Ok(None);
        }
        let music = music(request.project, &base);
        join(
            &cache,
            timeline,
            format,
            &names.clips,
            music,
            "part.mp4",
            &PREVIEW,
        )?;
        fs::rename(cache.join("part.mp4"), &path)?;
        delete_unused(request.project, &base, &cache)?;
    }
    Ok(Some(Preview {
        path,
        size: (format.width, format.height),
        rate: timeline.rate,
        frames: timeline.frames(),
        has_sound: request.project.data().music.is_some(),
    }))
}

/// File names that depend on everything that changes the pictures.
struct Names {
    clips: Vec<String>,
    video: String,
}

impl Names {
    fn new(project: &Project, base: &Path, timeline: &Timeline) -> Result<Self, RenderError> {
        let format = format(timeline, Some(MAX_SIDE))?;
        let look = format!("{VERSION} {format:?}");
        let mut clips = Vec::new();
        let mut video = vec![look.clone()];
        for ClipSource { clip, shot, media } in clip_sources(project, timeline)? {
            let lut = match &media.lut {
                Some(lut) => identity(&base.join(lut))?,
                None => String::new(),
            };
            let name = hash(&[
                look.clone(),
                identity(&base.join(&media.path))?,
                lut,
                format!("{} {} {}", shot.start, shot.end, clip.frames),
            ])?;
            video.push(format!("{name} {}", clip.dissolve));
            clips.push(format!("{name}.nut"));
        }
        if let Some((path, start)) = music(project, base) {
            video.push(format!("{} {start}", identity(&path)?));
        }
        Ok(Self {
            clips,
            video: format!("{}.mp4", hash(&video)?),
        })
    }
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

/// Deletes the previews that no timeline of the project uses any more.
fn delete_unused(project: &Project, base: &Path, cache: &Path) -> Result<(), RenderError> {
    let mut used = BTreeSet::new();
    for timeline in project.data().timelines.values() {
        let names = Names::new(project, base, timeline)?;
        used.extend(names.clips);
        used.insert(names.video);
    }
    for entry in fs::read_dir(cache)? {
        let entry = entry?;
        let is_unused = entry
            .file_name()
            .to_str()
            .is_some_and(|name| is_preview_name(name) && !used.contains(name));
        if is_unused {
            // Windows refuses to delete a file being played; it goes next time.
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// Only names made by [`hash`] are ever deleted.
fn is_preview_name(name: &str) -> bool {
    name.strip_suffix(".nut")
        .or_else(|| name.strip_suffix(".mp4"))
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
        for other in ["holiday.mp4", "part.nut", "lut.cube", &name] {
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
