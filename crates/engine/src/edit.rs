//! The changes that can be made to a project.

use std::path::PathBuf;

use rushes_domain::{
    Clip, Look, LutId, MediaId, Preset, Project, ProjectData, ProjectError, Shot, ShotId, Timeline,
    TimelineId,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// One change to a project. Clip positions count from 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edit {
    /// Adds a shot, or replaces it in every timeline that uses it.
    SetShot {
        /// Name of the shot.
        id: ShotId,
        /// New content.
        shot: Shot,
    },
    /// Takes a shot earlier or later in its source, keeping its length, in every timeline.
    ShiftShot {
        /// Name of the shot.
        id: ShotId,
        /// Distance in nanoseconds; negative is earlier. It stops at the start of the source.
        nanos: i64,
    },
    /// Changes some colour settings of a shot, in every timeline.
    ChangeLook {
        /// Name of the shot.
        id: ShotId,
        /// What to change.
        change: LookChange,
    },
    /// Chooses the table that converts the colours of a source video, for all its shots.
    SetCameraLut {
        /// Name of the source video.
        media: MediaId,
        /// Location, relative to the project file unless absolute. `None` keeps the colours of
        /// the file.
        lut: Option<PathBuf>,
    },
    /// Makes a colour table available to the shots.
    AddLut {
        /// Name of the table.
        id: LutId,
        /// Location, relative to the project file unless absolute.
        path: PathBuf,
    },
    /// Inserts a clip before position `at`; the number of clips appends it.
    InsertClip {
        /// Timeline to change.
        timeline: TimelineId,
        /// Position of the new clip.
        at: usize,
        /// Clip to insert.
        clip: Clip,
    },
    /// Replaces a clip.
    SetClip {
        /// Timeline to change.
        timeline: TimelineId,
        /// Position of the clip.
        at: usize,
        /// New content.
        clip: Clip,
    },
    /// Removes a clip.
    RemoveClip {
        /// Timeline to change.
        timeline: TimelineId,
        /// Position of the clip.
        at: usize,
    },
    /// Moves a clip so that it ends up at position `to`.
    MoveClip {
        /// Timeline to change.
        timeline: TimelineId,
        /// Current position.
        from: usize,
        /// Final position.
        to: usize,
    },
}

/// Settings of a [`Look`] to change. `None` keeps the current value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookChange {
    /// See [`Look::exposure`].
    pub exposure: Option<i16>,
    /// See [`Look::shadows`].
    pub shadows: Option<u8>,
    /// See [`Look::temperature`].
    pub temperature: Option<i8>,
    /// See [`Look::contrast`].
    pub contrast: Option<i8>,
    /// See [`Look::saturation`].
    pub saturation: Option<u8>,
    /// See [`Look::vibrance`].
    pub vibrance: Option<u8>,
    /// See [`Look::split_tone`].
    pub split_tone: Option<u8>,
    /// See [`Look::glow`].
    pub glow: Option<u8>,
    /// See [`Look::lut`].
    pub lut: Option<LutChoice>,
    /// See [`Look::lut_strength`].
    pub lut_strength: Option<u8>,
    /// See [`Look::lut_on_log`].
    pub lut_on_log: Option<bool>,
}

/// Which colour table a look uses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LutChoice {
    /// No table.
    Nothing,
    /// This table of the project.
    Use(LutId),
}

impl From<&Look> for LookChange {
    /// The change that gives exactly `look`, whatever the current one.
    fn from(look: &Look) -> Self {
        let lut = look.lut.clone().map_or(LutChoice::Nothing, LutChoice::Use);
        Self {
            exposure: Some(look.exposure),
            shadows: Some(look.shadows),
            temperature: Some(look.temperature),
            contrast: Some(look.contrast),
            saturation: Some(look.saturation),
            vibrance: Some(look.vibrance),
            split_tone: Some(look.split_tone),
            glow: Some(look.glow),
            lut: Some(lut),
            lut_strength: Some(look.lut_strength),
            lut_on_log: Some(look.lut_on_log),
        }
    }
}

impl From<Preset> for LookChange {
    /// Loads the preset and keeps the other settings.
    fn from(preset: Preset) -> Self {
        Self {
            contrast: Some(preset.contrast),
            saturation: Some(preset.saturation),
            vibrance: Some(preset.vibrance),
            split_tone: Some(preset.split_tone),
            glow: Some(preset.glow),
            ..Self::default()
        }
    }
}

impl LookChange {
    /// Uses a table of the project. Whether it is made for log colours is guessed from its name.
    #[must_use]
    pub fn use_lut(id: LutId) -> Self {
        Self {
            lut_on_log: Some(id.seems_made_for_log()),
            lut: Some(LutChoice::Use(id)),
            ..Self::default()
        }
    }

    fn apply_to(self, look: &Look) -> Look {
        Look {
            exposure: self.exposure.unwrap_or(look.exposure),
            shadows: self.shadows.unwrap_or(look.shadows),
            temperature: self.temperature.unwrap_or(look.temperature),
            contrast: self.contrast.unwrap_or(look.contrast),
            saturation: self.saturation.unwrap_or(look.saturation),
            vibrance: self.vibrance.unwrap_or(look.vibrance),
            split_tone: self.split_tone.unwrap_or(look.split_tone),
            glow: self.glow.unwrap_or(look.glow),
            lut: match self.lut {
                Some(LutChoice::Use(id)) => Some(id),
                Some(LutChoice::Nothing) => None,
                None => look.lut.clone(),
            },
            lut_strength: self.lut_strength.unwrap_or(look.lut_strength),
            lut_on_log: self.lut_on_log.unwrap_or(look.lut_on_log),
        }
    }
}

/// Why an [`Edit`] was refused. The project is then unchanged.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum EditError {
    /// The timeline does not exist.
    #[error("unknown timeline `{}`", .0.0)]
    UnknownTimeline(TimelineId),
    /// The shot does not exist.
    #[error("unknown shot `{}`", .0.0)]
    UnknownShot(ShotId),
    /// The source video does not exist.
    #[error("unknown media `{}`", .0.0)]
    UnknownMedia(MediaId),
    /// There is no such position in the timeline.
    #[error("no clip position {at} in timeline `{}`", .timeline.0)]
    UnknownPosition {
        /// Timeline concerned.
        timeline: TimelineId,
        /// Rejected position.
        at: usize,
    },
    /// The result would not be a valid project.
    #[error(transparent)]
    InvalidProject(#[from] ProjectError),
}

impl Edit {
    /// Returns a changed copy of `project`, which itself is left untouched.
    pub(crate) fn apply_to(self, project: &Project) -> Result<Project, EditError> {
        let mut data = project.data().clone();
        match self {
            Self::SetShot { id, shot } => {
                data.shots.insert(id, shot);
            }
            Self::ShiftShot { id, nanos } => shift(&mut data, &id, nanos)?,
            Self::ChangeLook { id, change } => {
                let Some(shot) = data.shots.get_mut(&id) else {
                    return Err(EditError::UnknownShot(id));
                };
                shot.look = change.apply_to(&shot.look);
            }
            Self::SetCameraLut { media: id, lut } => {
                let Some(media) = data.media.get_mut(&id) else {
                    return Err(EditError::UnknownMedia(id));
                };
                media.lut = lut;
            }
            Self::AddLut { id, path } => {
                data.luts.insert(id, path);
            }
            Self::InsertClip { timeline, at, clip } => {
                let clips = &mut timeline_mut(&mut data, &timeline)?.clips;
                if at > clips.len() {
                    return Err(EditError::UnknownPosition { timeline, at });
                }
                clips.insert(at, clip);
            }
            Self::SetClip { timeline, at, clip } => {
                let clips = &mut timeline_mut(&mut data, &timeline)?.clips;
                let Some(slot) = clips.get_mut(at) else {
                    return Err(EditError::UnknownPosition { timeline, at });
                };
                *slot = clip;
            }
            Self::RemoveClip { timeline, at } => {
                let clips = &mut timeline_mut(&mut data, &timeline)?.clips;
                if at >= clips.len() {
                    return Err(EditError::UnknownPosition { timeline, at });
                }
                clips.remove(at);
            }
            Self::MoveClip { timeline, from, to } => {
                let clips = &mut timeline_mut(&mut data, &timeline)?.clips;
                for at in [from, to] {
                    if at >= clips.len() {
                        return Err(EditError::UnknownPosition { timeline, at });
                    }
                }
                let clip = clips.remove(from);
                clips.insert(to, clip);
            }
        }
        Ok(Project::try_from(data)?)
    }
}

fn shift(data: &mut ProjectData, id: &ShotId, nanos: i64) -> Result<(), EditError> {
    let unknown = || EditError::UnknownShot(id.clone());
    let shot = data.shots.get_mut(id).ok_or_else(unknown)?;
    let media = data.media.get(&shot.media).ok_or_else(unknown)?;
    // A distance too large to count is refused by the check of the whole project.
    let step = media
        .rate
        .nearest_frame(nanos.unsigned_abs())
        .unwrap_or(u64::MAX);
    let step = if nanos < 0 {
        step.min(shot.start)
    } else {
        step
    };
    for frame in [&mut shot.start, &mut shot.end] {
        *frame = if nanos < 0 {
            frame.saturating_sub(step)
        } else {
            frame.saturating_add(step)
        };
    }
    Ok(())
}

fn timeline_mut<'a>(
    data: &'a mut ProjectData,
    id: &TimelineId,
) -> Result<&'a mut Timeline, EditError> {
    data.timelines
        .get_mut(id)
        .ok_or_else(|| EditError::UnknownTimeline(id.clone()))
}
