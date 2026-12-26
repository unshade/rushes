//! The project: source media, shots chosen in them, and timelines that arrange the shots.
//!
//! [`ProjectData`] is plain data that may be wrong. [`Project`] can only be obtained by checking
//! that data, so code receiving a `Project` never has to check it again.

use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{FrameRate, Grade, Look, LutId};

/// Version of the project file written by this program.
pub const FORMAT: u32 = 1;

/// Longest accepted timeline, in frames: more than 19 days at 60 fps.
const MAX_TIMELINE_FRAMES: u64 = 100_000_000;

/// Name of a source file inside a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MediaId(pub String);

/// Name of a shot inside a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ShotId(pub String);

/// Name of a timeline inside a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TimelineId(pub String);

/// A source video. It is only ever read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Media {
    /// Location, relative to the project file unless absolute.
    pub path: PathBuf,
    /// Frame rate of the file.
    pub rate: FrameRate,
    /// Number of frames in the file.
    pub frames: u64,
    /// Colour table (`.cube`) that converts the camera's log colours to normal ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lut: Option<PathBuf>,
}

impl Media {
    /// Name of the table that converts the camera's colours, as shown to the user.
    #[must_use]
    pub fn lut_name(&self) -> Option<&str> {
        self.lut.as_ref()?.file_stem()?.to_str()
    }
}

/// A passage of a source video, shared by every timeline that uses it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    /// Source video.
    pub media: MediaId,
    /// First source frame.
    pub start: u64,
    /// Source frame after the last one.
    pub end: u64,
    /// Colours.
    #[serde(default, skip_serializing_if = "Look::is_neutral")]
    pub look: Look,
}

impl Shot {
    /// Source frame shown `offset` frames into a clip that stretches this shot over `frames`.
    ///
    /// Returns `None` when the clip is empty or the offset is outside of it.
    #[must_use]
    pub fn source_frame(&self, offset: u64, frames: u64) -> Option<u64> {
        if offset >= frames {
            return None;
        }
        let length = u128::from(self.end.checked_sub(self.start)?);
        let advance = u128::from(offset)
            .checked_mul(length)?
            .checked_div(u128::from(frames))?;
        self.start.checked_add(u64::try_from(advance).ok()?)
    }
}

/// One use of a shot in a timeline. The shot is retimed to fill `frames`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    /// Shot to show.
    pub shot: ShotId,
    /// Length on the timeline, in timeline frames.
    pub frames: u64,
    /// Frames shared with the previous clip while one dissolves into the other; 0 is a cut.
    #[serde(default)]
    pub dissolve: u64,
}

/// An output video: its format and its clips, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timeline {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Output frame rate.
    pub rate: FrameRate,
    /// Clips in playing order. Positions follow from their lengths, so gaps cannot exist.
    pub clips: Vec<Clip>,
}

impl Timeline {
    /// Clips with the timeline frame on which each one starts.
    pub fn placed_clips(&self) -> impl Iterator<Item = (u64, &Clip)> {
        self.clips.iter().scan(0_u64, |end, clip| {
            let start = end.saturating_sub(clip.dissolve);
            *end = start.saturating_add(clip.frames);
            Some((start, clip))
        })
    }

    /// Position of the clip on screen at `frame`, and how many frames into that clip it is.
    ///
    /// During a dissolve this is the incoming clip.
    #[must_use]
    pub fn clip_at(&self, frame: u64) -> Option<(usize, u64)> {
        if frame >= self.frames() {
            return None;
        }
        self.placed_clips()
            .enumerate()
            .take_while(|(_, (start, _))| *start <= frame)
            .last()
            .and_then(|(index, (start, _))| Some((index, frame.checked_sub(start)?)))
    }

    /// Picture size with the shape of this timeline and `side` pixels on the longest side.
    #[must_use]
    pub fn size_within(&self, side: u32) -> (u32, u32) {
        let longest = u64::from(self.width.max(self.height));
        let scale = |length: u32| {
            u64::from(length)
                .checked_mul(u64::from(side))
                .and_then(|scaled| scaled.checked_div(longest))
                .and_then(|scaled| u32::try_from(scaled).ok())
                .unwrap_or(side)
                .max(1)
        };
        (scale(self.width), scale(self.height))
    }

    /// Total length in frames.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.placed_clips()
            .last()
            .map_or(0, |(start, clip)| start.saturating_add(clip.frames))
    }
}

/// The music track of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Music {
    /// Location, relative to the project file unless absolute.
    pub path: PathBuf,
    /// Position in the track, in nanoseconds, heard on the first frame.
    pub start_nanos: u64,
}

/// Unchecked content of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectData {
    /// Version of the file format, see [`FORMAT`].
    pub format: u32,
    /// Source videos.
    pub media: BTreeMap<MediaId, Media>,
    /// Colour tables available to the shots, relative to the project file unless absolute.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub luts: BTreeMap<LutId, PathBuf>,
    /// Music, if any.
    pub music: Option<Music>,
    /// Passages chosen in the source videos.
    pub shots: BTreeMap<ShotId, Shot>,
    /// Output videos.
    pub timelines: BTreeMap<TimelineId, Timeline>,
}

impl ProjectData {
    /// Colours of a shot, or `None` if it refers to something missing.
    #[must_use]
    pub fn grade(&self, shot: &Shot) -> Option<Grade> {
        let lut = match &shot.look.lut {
            Some(id) => Some(self.luts.get(id)?.clone()),
            None => None,
        };
        Some(Grade {
            camera: self.media.get(&shot.media)?.lut.clone(),
            lut,
            look: shot.look.clone(),
        })
    }
}

/// A project whose content has been checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ProjectData")]
pub struct Project(ProjectData);

/// Why a [`ProjectData`] is not a valid [`Project`].
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProjectError {
    /// The file was written by an incompatible version.
    #[error("project format {0} is not supported (expected {FORMAT})")]
    UnsupportedFormat(u32),
    /// A shot uses a source video that is not in the project.
    #[error("shot `{}` uses unknown media `{}`", .shot.0, .media.0)]
    UnknownMedia {
        /// Faulty shot.
        shot: ShotId,
        /// Missing media.
        media: MediaId,
    },
    /// A shot is empty, reversed, or goes past the end of its source video.
    #[error("shot `{}` has an invalid source range {start}..{end} (media has {frames} frames)", .shot.0)]
    InvalidRange {
        /// Faulty shot.
        shot: ShotId,
        /// First source frame.
        start: u64,
        /// Source frame after the last one.
        end: u64,
        /// Length of the source video.
        frames: u64,
    },
    /// A shot uses a colour table that is not in the project.
    #[error("shot `{}` uses unknown LUT `{}`", .shot.0, .lut.0)]
    UnknownLut {
        /// Faulty shot.
        shot: ShotId,
        /// Missing table.
        lut: LutId,
    },
    /// A colour setting is outside its limits.
    #[error("`{setting}` of shot `{}` is outside its limits", .shot.0)]
    InvalidLook {
        /// Faulty shot.
        shot: ShotId,
        /// Name of the setting.
        setting: &'static str,
    },
    /// Video encoders need even, non-zero dimensions.
    #[error("timeline `{}` has an invalid size {width}x{height}", .timeline.0)]
    InvalidSize {
        /// Faulty timeline.
        timeline: TimelineId,
        /// Rejected width.
        width: u32,
        /// Rejected height.
        height: u32,
    },
    /// The timeline exceeds the supported length.
    #[error("timeline `{}` is too long", .0.0)]
    TooLong(TimelineId),
    /// A clip uses a shot that is not in the project.
    #[error("clip {clip} of timeline `{}` uses unknown shot `{}`", .timeline.0, .shot.0)]
    UnknownShot {
        /// Timeline of the clip.
        timeline: TimelineId,
        /// Position of the clip, from 0.
        clip: usize,
        /// Missing shot.
        shot: ShotId,
    },
    /// A clip has no frames.
    #[error("clip {clip} of timeline `{}` is empty", .timeline.0)]
    EmptyClip {
        /// Timeline of the clip.
        timeline: TimelineId,
        /// Position of the clip, from 0.
        clip: usize,
    },
    /// A dissolve is longer than the clips it joins, or runs into another dissolve.
    #[error("the dissolve into clip {clip} of timeline `{}` does not fit", .timeline.0)]
    DissolveTooLong {
        /// Timeline of the clip.
        timeline: TimelineId,
        /// Position of the clip, from 0.
        clip: usize,
    },
}

impl Project {
    /// Read access to the content.
    #[must_use]
    pub fn data(&self) -> &ProjectData {
        &self.0
    }
}

impl TryFrom<ProjectData> for Project {
    type Error = ProjectError;

    fn try_from(data: ProjectData) -> Result<Self, Self::Error> {
        if data.format != FORMAT {
            return Err(ProjectError::UnsupportedFormat(data.format));
        }
        for (id, shot) in &data.shots {
            check_shot(id, shot, &data.media)?;
            check_look(id, &shot.look, &data.luts)?;
        }
        for (id, timeline) in &data.timelines {
            check_timeline(id, timeline, &data.shots)?;
        }
        Ok(Self(data))
    }
}

fn check_shot(
    id: &ShotId,
    shot: &Shot,
    media: &BTreeMap<MediaId, Media>,
) -> Result<(), ProjectError> {
    let Some(source) = media.get(&shot.media) else {
        return Err(ProjectError::UnknownMedia {
            shot: id.clone(),
            media: shot.media.clone(),
        });
    };
    if shot.start >= shot.end || shot.end > source.frames {
        return Err(ProjectError::InvalidRange {
            shot: id.clone(),
            start: shot.start,
            end: shot.end,
            frames: source.frames,
        });
    }
    Ok(())
}

fn check_look(
    id: &ShotId,
    look: &Look,
    luts: &BTreeMap<LutId, PathBuf>,
) -> Result<(), ProjectError> {
    if let Some(setting) = look.invalid_setting() {
        return Err(ProjectError::InvalidLook {
            shot: id.clone(),
            setting,
        });
    }
    match &look.lut {
        Some(lut) if !luts.contains_key(lut) => Err(ProjectError::UnknownLut {
            shot: id.clone(),
            lut: lut.clone(),
        }),
        _ => Ok(()),
    }
}

fn check_timeline(
    id: &TimelineId,
    timeline: &Timeline,
    shots: &BTreeMap<ShotId, Shot>,
) -> Result<(), ProjectError> {
    let is_valid_side = |side: u32| side > 0 && side.is_multiple_of(2);
    if !is_valid_side(timeline.width) || !is_valid_side(timeline.height) {
        return Err(ProjectError::InvalidSize {
            timeline: id.clone(),
            width: timeline.width,
            height: timeline.height,
        });
    }
    // Frames of the previous clip that are not already used by its own dissolve.
    let mut available = 0;
    for (index, clip) in timeline.clips.iter().enumerate() {
        if !shots.contains_key(&clip.shot) {
            return Err(ProjectError::UnknownShot {
                timeline: id.clone(),
                clip: index,
                shot: clip.shot.clone(),
            });
        }
        if clip.frames == 0 {
            return Err(ProjectError::EmptyClip {
                timeline: id.clone(),
                clip: index,
            });
        }
        let remaining = clip.frames.checked_sub(clip.dissolve);
        match remaining {
            Some(remaining) if clip.dissolve <= available => available = remaining,
            _ => {
                return Err(ProjectError::DissolveTooLong {
                    timeline: id.clone(),
                    clip: index,
                });
            }
        }
    }
    if timeline.frames() > MAX_TIMELINE_FRAMES {
        return Err(ProjectError::TooLong(id.clone()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(frames: u64, dissolve: u64) -> Clip {
        Clip {
            shot: ShotId("lake".into()),
            frames,
            dissolve,
        }
    }

    /// One 1000-frame video, one shot, and one timeline holding `clips`.
    fn data(clips: Vec<Clip>) -> ProjectData {
        let rate = FrameRate::new(60, 1).unwrap();
        ProjectData {
            format: FORMAT,
            media: BTreeMap::from([(
                MediaId("a".into()),
                Media {
                    path: "a.mp4".into(),
                    rate,
                    frames: 1000,
                    lut: None,
                },
            )]),
            luts: BTreeMap::new(),
            music: None,
            shots: BTreeMap::from([(
                ShotId("lake".into()),
                Shot {
                    media: MediaId("a".into()),
                    start: 100,
                    end: 400,
                    look: Look::default(),
                },
            )]),
            timelines: BTreeMap::from([(
                TimelineId("classic".into()),
                Timeline {
                    width: 3840,
                    height: 2160,
                    rate,
                    clips,
                },
            )]),
        }
    }

    fn error(data: ProjectData) -> ProjectError {
        Project::try_from(data).unwrap_err()
    }

    #[test]
    fn dissolves_overlap_the_previous_clip() {
        let project =
            Project::try_from(data(vec![clip(100, 0), clip(80, 20), clip(50, 0)])).unwrap();
        let timeline = &project.data().timelines[&TimelineId("classic".into())];

        let starts: Vec<u64> = timeline.placed_clips().map(|(start, _)| start).collect();

        assert_eq!(starts, [0, 80, 160]);
        assert_eq!(timeline.frames(), 210);
    }

    #[test]
    fn clip_at_prefers_the_incoming_clip_of_a_dissolve() {
        let data = data(vec![clip(100, 0), clip(80, 20)]);
        let timeline = &data.timelines[&TimelineId("classic".into())];

        for (frame, expected) in [
            (0, Some((0, 0))),
            (79, Some((0, 79))),
            (80, Some((1, 0))),
            (159, Some((1, 79))),
            (160, None),
        ] {
            assert_eq!(timeline.clip_at(frame), expected);
        }
    }

    #[test]
    fn source_frame_spreads_the_shot_over_the_clip() {
        let shot = Shot {
            media: MediaId("a".into()),
            start: 100,
            end: 150,
            look: Look::default(),
        };

        for (offset, frames, expected) in [
            (0, 20, Some(100)),
            (1, 20, Some(102)),
            (19, 20, Some(147)),
            (20, 20, None),
            (0, 0, None),
        ] {
            assert_eq!(shot.source_frame(offset, frames), expected);
        }
    }

    #[test]
    fn an_empty_timeline_is_valid_and_has_no_frames() {
        let project = Project::try_from(data(vec![])).unwrap();

        assert_eq!(
            project.data().timelines[&TimelineId("classic".into())].frames(),
            0
        );
    }

    #[test]
    fn rejects_another_file_format() {
        let mut data = data(vec![]);
        data.format = 2;

        assert_eq!(error(data), ProjectError::UnsupportedFormat(2));
    }

    #[test]
    fn rejects_a_shot_with_unknown_media() {
        let mut data = data(vec![]);
        data.media.clear();

        assert!(matches!(error(data), ProjectError::UnknownMedia { .. }));
    }

    #[test]
    fn rejects_empty_reversed_and_too_long_source_ranges() {
        for (start, end) in [(100, 100), (200, 100), (900, 1001)] {
            let mut data = data(vec![]);
            let shot = data.shots.get_mut(&ShotId("lake".into())).unwrap();
            (shot.start, shot.end) = (start, end);

            assert!(matches!(error(data), ProjectError::InvalidRange { .. }));
        }
    }

    #[test]
    fn rejects_a_look_with_an_unknown_lut_or_an_excessive_setting() {
        let with_look = |look| {
            let mut data = data(vec![]);
            data.shots.get_mut(&ShotId("lake".into())).unwrap().look = look;
            error(data)
        };

        let unknown = with_look(Look {
            lut: Some(LutId("teal".into())),
            ..Look::default()
        });
        let excessive = with_look(Look {
            exposure: 301,
            ..Look::default()
        });

        assert!(matches!(unknown, ProjectError::UnknownLut { .. }));
        assert!(excessive.to_string().contains("exposure"));
    }

    #[test]
    fn a_neutral_look_is_not_written_and_a_partial_one_is_completed() {
        let project = Project::try_from(data(vec![])).unwrap();
        let text = serde_json::to_string(&project).unwrap();
        assert!(!text.contains("look") && !text.contains("luts"));

        let look: Look = serde_json::from_str(r#"{"glow":80}"#).unwrap();
        assert_eq!((look.glow, look.saturation), (80, 100));
    }

    #[test]
    fn rejects_zero_and_odd_sizes() {
        for width in [0, 1921] {
            let mut data = data(vec![]);
            data.timelines
                .get_mut(&TimelineId("classic".into()))
                .unwrap()
                .width = width;

            assert!(matches!(error(data), ProjectError::InvalidSize { .. }));
        }
    }

    #[test]
    fn rejects_a_clip_with_an_unknown_shot() {
        let mut data = data(vec![clip(10, 0)]);
        data.shots.clear();

        assert!(matches!(
            error(data),
            ProjectError::UnknownShot { clip: 0, .. }
        ));
    }

    #[test]
    fn rejects_an_empty_clip() {
        assert!(matches!(
            error(data(vec![clip(0, 0)])),
            ProjectError::EmptyClip { clip: 0, .. }
        ));
    }

    #[test]
    fn rejects_dissolves_that_do_not_fit() {
        let cases = [
            (vec![clip(50, 10)], 0),              // nothing before the first clip
            (vec![clip(50, 0), clip(80, 51)], 1), // longer than the previous clip
            (vec![clip(50, 0), clip(20, 21)], 1), // longer than its own clip
            (vec![clip(50, 0), clip(50, 30), clip(50, 21)], 2), // runs into the other dissolve
        ];
        for (clips, faulty) in cases {
            assert!(matches!(
                error(data(clips)),
                ProjectError::DissolveTooLong { clip, .. } if clip == faulty
            ));
        }
    }

    #[test]
    fn rejects_a_timeline_whose_length_would_overflow() {
        assert!(matches!(
            error(data(vec![clip(u64::MAX, 0), clip(u64::MAX, 0)])),
            ProjectError::TooLong(_)
        ));
    }

    #[test]
    fn a_misspelled_field_in_a_file_is_an_error() {
        let result: Result<Clip, _> =
            serde_json::from_str(r#"{"shot":"lake","frames":10,"disolve":5}"#);

        assert!(result.unwrap_err().to_string().contains("disolve"));
    }
}
