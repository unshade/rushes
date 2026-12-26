//! The changes that can be made to a project.

use rushes_domain::{Clip, Project, ProjectData, ProjectError, Shot, ShotId, Timeline, TimelineId};
use thiserror::Error;

/// One change to a project. Clip positions count from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Adds a shot, or replaces it in every timeline that uses it.
    SetShot {
        /// Name of the shot.
        id: ShotId,
        /// New content.
        shot: Shot,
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

/// Why an [`Edit`] was refused. The project is then unchanged.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum EditError {
    /// The timeline does not exist.
    #[error("unknown timeline `{}`", .0.0)]
    UnknownTimeline(TimelineId),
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

fn timeline_mut<'a>(
    data: &'a mut ProjectData,
    id: &TimelineId,
) -> Result<&'a mut Timeline, EditError> {
    data.timelines
        .get_mut(id)
        .ok_or_else(|| EditError::UnknownTimeline(id.clone()))
}
