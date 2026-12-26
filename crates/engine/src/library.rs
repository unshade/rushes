//! Colour tables installed on this computer, ready for any project.

use std::path::{Path, PathBuf};

use rushes_domain::{LutId, ProjectData};

use crate::Edit;

/// The installed colour tables. Errors are explanations for the user or the agent.
pub trait LutLibrary {
    /// Names of the installed tables, sorted.
    ///
    /// # Errors
    /// Fails when the library cannot be read.
    fn list(&self) -> Result<Vec<String>, String>;

    /// Copies a `.cube` file into the library, and returns its name there.
    ///
    /// # Errors
    /// Fails when the file is not a usable table, or when another one has this name.
    fn install(&self, file: &Path) -> Result<String, String>;

    /// Copies an installed table next to a project, so that the project can move to another
    /// computer. Returns its path relative to `project_folder`.
    ///
    /// # Errors
    /// Fails when the table is not installed or cannot be copied.
    fn copy_to_project(&self, name: &str, project_folder: &Path) -> Result<PathBuf, String>;
}

/// Location of the table `name` for a source video, relative to `project_folder` unless absolute.
///
/// # Errors
/// Fails when the project does not have the table and the library cannot provide it.
pub fn camera_lut(
    library: &dyn LutLibrary,
    project: &ProjectData,
    project_folder: &Path,
    name: &str,
) -> Result<PathBuf, String> {
    match project.luts.get(&LutId(name.to_owned())) {
        Some(path) => Ok(path.clone()),
        None => library.copy_to_project(name, project_folder),
    }
}

/// The edit needed before a shot can use the table `name`: none if the project already has it.
///
/// # Errors
/// Fails when the project does not have the table and the library cannot provide it.
pub fn provide_lut(
    library: &dyn LutLibrary,
    project: &ProjectData,
    project_folder: &Path,
    name: &str,
) -> Result<Option<Edit>, String> {
    let id = LutId(name.to_owned());
    if project.luts.contains_key(&id) {
        return Ok(None);
    }
    let path = library.copy_to_project(name, project_folder)?;
    Ok(Some(Edit::AddLut { id, path }))
}
