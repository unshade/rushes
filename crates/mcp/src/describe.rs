//! The project as told to the agent: in milliseconds, with everything needed to choose an edit.

use std::{collections::BTreeMap, path::Path};

use rushes_domain::{Clip, FrameRate, Look, Project, Shot, Timeline};
use rushes_engine::Snapshot;
use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct Description<'a> {
    project_file: String,
    revision: u64,
    is_saved: bool,
    user_is_looking_at: LookingAt<'a>,
    timelines: BTreeMap<&'a str, TimelineInfo<'a>>,
    shots: BTreeMap<&'a str, ShotInfo<'a>>,
    media: BTreeMap<&'a str, MediaInfo<'a>>,
    music: Option<MusicInfo>,
}

#[derive(Serialize)]
struct LookingAt<'a> {
    timeline: &'a str,
    at_ms: Option<u64>,
    clip_on_screen: Option<usize>,
    selected_clip: Option<usize>,
}

#[derive(Serialize)]
struct TimelineInfo<'a> {
    size: String,
    length_ms: Option<u64>,
    clips: Vec<ClipInfo<'a>>,
}

#[derive(Serialize)]
struct ClipInfo<'a> {
    at: usize,
    shot: &'a str,
    start_ms: Option<u64>,
    length_ms: Option<u64>,
    dissolve_ms: Option<u64>,
    speed_percent: Option<u64>,
}

#[derive(Serialize)]
struct ShotInfo<'a> {
    media: &'a str,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
    /// Left out when it changes nothing.
    #[serde(skip_serializing_if = "Look::is_neutral")]
    look: &'a Look,
}

#[derive(Serialize)]
struct MediaInfo<'a> {
    file: String,
    length_ms: Option<u64>,
    camera_lut: Option<&'a str>,
}

#[derive(Serialize)]
struct MusicInfo {
    file: String,
    starts_at_ms: u64,
}

impl<'a> Description<'a> {
    pub(crate) fn new(project_file: &Path, snapshot: &'a Snapshot) -> Self {
        let data = snapshot.project.data();
        let shown = data.timelines.get(&snapshot.timeline);
        Self {
            project_file: project_file.display().to_string(),
            revision: snapshot.revision,
            is_saved: snapshot.is_saved,
            user_is_looking_at: LookingAt {
                timeline: &snapshot.timeline.0,
                at_ms: shown.and_then(|timeline| to_ms(timeline.rate, snapshot.playhead)),
                clip_on_screen: shown
                    .and_then(|timeline| timeline.clip_at(snapshot.playhead))
                    .map(|(index, _)| index),
                selected_clip: snapshot.selected,
            },
            timelines: data
                .timelines
                .iter()
                .map(|(id, timeline)| (id.0.as_str(), describe(&snapshot.project, timeline)))
                .collect(),
            shots: data
                .shots
                .iter()
                .map(|(id, shot)| {
                    let rate = data.media.get(&shot.media).map(|media| media.rate);
                    let info = ShotInfo {
                        media: &shot.media.0,
                        start_ms: rate.and_then(|rate| to_ms(rate, shot.start)),
                        end_ms: rate.and_then(|rate| to_ms(rate, shot.end)),
                        look: &shot.look,
                    };
                    (id.0.as_str(), info)
                })
                .collect(),
            media: data
                .media
                .iter()
                .map(|(id, media)| {
                    let info = MediaInfo {
                        file: media.path.display().to_string(),
                        length_ms: to_ms(media.rate, media.frames),
                        camera_lut: media.lut_name(),
                    };
                    (id.0.as_str(), info)
                })
                .collect(),
            music: data.music.as_ref().map(|music| MusicInfo {
                file: music.path.display().to_string(),
                starts_at_ms: music.start_nanos / 1_000_000,
            }),
        }
    }
}

fn describe<'a>(project: &'a Project, timeline: &'a Timeline) -> TimelineInfo<'a> {
    let clips = timeline.placed_clips().enumerate();
    TimelineInfo {
        size: format!("{}x{}", timeline.width, timeline.height),
        length_ms: to_ms(timeline.rate, timeline.frames()),
        clips: clips
            .map(|(at, (start, clip))| ClipInfo {
                at,
                shot: &clip.shot.0,
                start_ms: to_ms(timeline.rate, start),
                length_ms: to_ms(timeline.rate, clip.frames),
                dissolve_ms: to_ms(timeline.rate, clip.dissolve),
                speed_percent: speed(project, timeline.rate, clip),
            })
            .collect(),
    }
}

fn speed(project: &Project, rate: FrameRate, clip: &Clip) -> Option<u64> {
    let Shot {
        media, start, end, ..
    } = project.data().shots.get(&clip.shot)?;
    let media = project.data().media.get(media)?;
    let source = media.rate.start_of(end.checked_sub(*start)?)?;
    source
        .checked_mul(100)?
        .checked_div(rate.start_of(clip.frames)?)
}

/// Start of a frame to the nearest millisecond, from which [`to_frame`] finds the frame again.
pub(crate) fn to_ms(rate: FrameRate, frame: u64) -> Option<u64> {
    Some(rate.start_of(frame)?.checked_add(500_000)? / 1_000_000)
}

pub(crate) fn to_frame(rate: FrameRate, ms: u64) -> Result<u64, String> {
    ms.checked_mul(1_000_000)
        .and_then(|nanos| rate.nearest_frame(nanos))
        .ok_or_else(|| format!("{ms} ms is too long"))
}
