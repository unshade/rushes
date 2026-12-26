//! The colour tables installed on this computer: `.cube` files in one folder.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use directories::ProjectDirs;
use rushes_engine::LutLibrary;

/// Folder of the tables, inside the library and next to a project.
const FOLDER: &str = "luts";

pub(crate) struct Library {
    folder: PathBuf,
}

impl Library {
    /// The library of the current user.
    pub(crate) fn open() -> anyhow::Result<Self> {
        let folders =
            ProjectDirs::from("", "", "rushes").context("the system has no data folder")?;
        Ok(Self {
            folder: folders.data_dir().join(FOLDER),
        })
    }

    fn names(&self) -> anyhow::Result<Vec<String>> {
        let entries = match fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            // Nothing has been installed yet.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).context("cannot read the installed LUTs"),
        };
        let mut names = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if is_cube(&path)
                && let Some(name) = path.file_stem().and_then(OsStr::to_str)
            {
                names.push(name.to_owned());
            }
        }
        names.sort_unstable();
        Ok(names)
    }

    fn add(&self, file: &Path) -> anyhow::Result<String> {
        if !is_cube(file) {
            bail!("only LUTs in .cube files can be installed");
        }
        rushes_media::check_lut(file)?;
        let name = file
            .file_stem()
            .and_then(OsStr::to_str)
            .context("this file name cannot be read")?;
        copy(file, &self.folder, name)?;
        Ok(name.to_owned())
    }

    fn provide(&self, name: &str, project_folder: &Path) -> anyhow::Result<PathBuf> {
        // Also refuses names that would lead out of the folder.
        if !self.names()?.iter().any(|installed| installed == name) {
            bail!("the LUT `{name}` is not installed");
        }
        let file = self.folder.join(format!("{name}.cube"));
        copy(&file, &project_folder.join(FOLDER), name)?;
        Ok(Path::new(FOLDER).join(format!("{name}.cube")))
    }
}

fn is_cube(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("cube"))
}

/// Copies `file` to `folder/name.cube`. Never replaces another table.
fn copy(file: &Path, folder: &Path, name: &str) -> anyhow::Result<()> {
    let content = fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
    let target = folder.join(format!("{name}.cube"));
    match fs::read(&target) {
        Ok(existing) if existing == content => return Ok(()),
        Ok(_) => bail!(
            "{} is another LUT with the same name; rename yours first",
            target.display()
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context(format!("cannot read {}", target.display())),
    }
    fs::create_dir_all(folder)?;
    // Renamed once complete, so that an interrupted copy is never used.
    let mut copy = tempfile::NamedTempFile::new_in(folder)?;
    io::Write::write_all(&mut copy, &content)?;
    copy.persist_noclobber(&target)
        .with_context(|| format!("cannot write {}", target.display()))?;
    Ok(())
}

impl LutLibrary for Library {
    fn list(&self) -> Result<Vec<String>, String> {
        self.names().map_err(|error| format!("{error:#}"))
    }

    fn install(&self, file: &Path) -> Result<String, String> {
        self.add(file).map_err(|error| format!("{error:#}"))
    }

    fn copy_to_project(&self, name: &str, project_folder: &Path) -> Result<PathBuf, String> {
        self.provide(name, project_folder)
            .map_err(|error| format!("{error:#}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";

    #[test]
    fn an_installed_lut_is_copied_next_to_the_project() {
        let folder = tempfile::tempdir().unwrap();
        let library = Library {
            folder: folder.path().join("library"),
        };
        let file = folder.path().join("Teal & Orange.CUBE");
        fs::write(&file, TABLE).unwrap();
        assert_eq!(library.list().unwrap(), Vec::<String>::new());

        assert_eq!(library.install(&file).unwrap(), "Teal & Orange");
        assert_eq!(library.install(&file).unwrap(), "Teal & Orange", "again");
        assert_eq!(library.list().unwrap(), ["Teal & Orange"]);

        let project = folder.path().join("project");
        let path = library.copy_to_project("Teal & Orange", &project).unwrap();
        assert_eq!(fs::read_to_string(project.join(path)).unwrap(), TABLE);
    }

    #[test]
    fn a_lut_never_replaces_another_one() {
        let folder = tempfile::tempdir().unwrap();
        let library = Library {
            folder: folder.path().join("library"),
        };
        let file = folder.path().join("a.cube");
        fs::write(&file, TABLE).unwrap();
        library.install(&file).unwrap();
        fs::write(&file, format!("# other\n{TABLE}")).unwrap();

        assert!(library.install(&file).unwrap_err().contains("same name"));

        let installed = fs::read_to_string(folder.path().join("library/a.cube")).unwrap();
        assert_eq!(installed, TABLE);
    }

    #[test]
    fn unusable_files_and_unknown_names_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let library = Library {
            folder: folder.path().join("library"),
        };
        for name in ["movie.mp4", "text.cube"] {
            fs::write(folder.path().join(name), "hello").unwrap();
            assert!(library.install(&folder.path().join(name)).is_err());
        }
        assert!(library.copy_to_project("../text", folder.path()).is_err());
        assert_eq!(library.list().unwrap(), Vec::<String>::new());
    }
}
