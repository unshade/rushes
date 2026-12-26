//! What another program can ask of the window that holds the project.

use std::sync::mpsc::Sender;

use rushes_domain::{Project, TimelineId};
use serde::{Deserialize, Serialize};

use crate::Edit;

/// A request to the window. Those that change the project give the revision they are based on, and
/// are refused if the project has changed since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// Only asks for the current state.
    Read,
    /// Makes several edits, undone together.
    Edit {
        /// Expected revision.
        revision: u64,
        /// Edits, in order.
        edits: Vec<Edit>,
        /// Explanation shown to the user.
        note: String,
    },
    /// Undoes the last change, whoever made it.
    Undo {
        /// Expected revision.
        revision: u64,
    },
    /// Shows a frame to the user.
    Show {
        /// Timeline to show.
        timeline: TimelineId,
        /// Timeline frame.
        frame: u64,
        /// Whether to play from there.
        play: bool,
    },
}

/// State of the window after a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The project, with its unsaved changes.
    pub project: Project,
    /// See [`Editor::revision`](crate::Editor::revision).
    pub revision: u64,
    /// Whether the project file is up to date.
    pub is_saved: bool,
    /// Timeline on screen.
    pub timeline: TimelineId,
    /// Timeline frame on screen.
    pub playhead: u64,
    /// Position of the selected clip in that timeline.
    pub selected: Option<usize>,
}

/// The state after a request, or why it was refused.
pub type Reply = Result<Snapshot, String>;

/// A request on its way to the window.
#[derive(Debug)]
pub struct Incoming {
    /// What is asked.
    pub request: Request,
    /// Where to send the reply.
    pub reply: Sender<Reply>,
}
