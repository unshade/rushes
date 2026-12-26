//! An open project with its undo history.

use std::mem;

use rushes_domain::Project;

use crate::{Edit, EditError};

/// Holds the current project and every state needed to undo and redo.
///
/// History keeps whole projects: they are a few kilobytes of text, and restoring a copy cannot go
/// wrong the way computing a reverse edit can.
#[derive(Debug)]
pub struct Editor {
    current: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
}

impl Editor {
    /// Opens `project` with an empty history.
    #[must_use]
    pub fn new(project: Project) -> Self {
        Self {
            current: project,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// The project in its current state.
    #[must_use]
    pub fn project(&self) -> &Project {
        &self.current
    }

    /// Makes a change and forgets the edits that could be redone.
    ///
    /// # Errors
    /// Returns [`EditError`] when the edit does not make sense. Nothing changes in that case.
    pub fn apply(&mut self, edit: Edit) -> Result<(), EditError> {
        let changed = edit.apply_to(&self.current)?;
        self.undo.push(mem::replace(&mut self.current, changed));
        self.redo.clear();
        Ok(())
    }

    /// Whether there is an edit to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether there is an undone edit to make again.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Goes back one edit. Returns `false` when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(mem::replace(&mut self.current, previous));
        true
    }

    /// Makes the last undone edit again. Returns `false` when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(mem::replace(&mut self.current, next));
        true
    }
}
