//! The project on disk.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use rushes_domain::Project;

/// A project file and the text last read from it or written to it.
pub(crate) struct ProjectFile {
    path: PathBuf,
    text: String,
}

impl ProjectFile {
    pub(crate) fn open(path: &Path) -> anyhow::Result<(Self, Project)> {
        // `project.json` alone has an empty parent, so the path is completed first.
        let path = std::path::absolute(path)?;
        let text =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let project = serde_json::from_str(&text)
            .with_context(|| format!("invalid project {}", path.display()))?;
        Ok((Self { path, text }, project))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Folder that relative paths of the project start from.
    pub(crate) fn folder(&self) -> &Path {
        self.path.parent().unwrap_or(&self.path)
    }

    /// Replaces the file in one step, so that a crash leaves either the old or the new version.
    pub(crate) fn save(&mut self, project: &Project) -> anyhow::Result<()> {
        let on_disk = fs::read_to_string(&self.path)
            .with_context(|| format!("cannot read {}", self.path.display()))?;
        if on_disk != self.text {
            bail!("the file was changed by another program; nothing was saved");
        }
        let mut text = serde_json::to_string_pretty(project)?;
        text.push('\n');
        let mut file = tempfile::NamedTempFile::new_in(self.folder())?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(&self.path)?;
        self.text = text;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../examples/chablais.json");

    #[test]
    fn a_saved_project_reads_back_the_same_and_can_be_saved_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("project.json");
        fs::write(&path, EXAMPLE).unwrap();
        let (mut file, project) = ProjectFile::open(&path).unwrap();

        file.save(&project).unwrap();
        file.save(&project).unwrap();

        assert_eq!(ProjectFile::open(&path).unwrap().1, project);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_file_changed_by_someone_else_is_not_overwritten() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("project.json");
        fs::write(&path, EXAMPLE).unwrap();
        let (mut file, project) = ProjectFile::open(&path).unwrap();
        fs::write(&path, "someone else's work").unwrap();

        let error = file.save(&project).unwrap_err();

        assert!(error.to_string().contains("another program"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "someone else's work");
    }
}
