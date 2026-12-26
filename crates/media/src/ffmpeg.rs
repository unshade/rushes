//! Runs the FFmpeg programs without a shell, so file names are never interpreted.

use std::{
    ffi::{OsStr, OsString},
    io,
    path::Path,
    process::{Command, Stdio},
};

use thiserror::Error;

/// Why FFmpeg could not do its work.
#[derive(Debug, Error)]
pub enum MediaError {
    /// The program could not be started.
    #[error("cannot run `{program}`; is FFmpeg installed and in PATH?")]
    Start {
        /// Program name.
        program: &'static str,
        /// Cause.
        source: io::Error,
    },
    /// The program reported a failure.
    #[error("`{program}` failed: {message}")]
    Failed {
        /// Program name.
        program: &'static str,
        /// What it printed.
        message: String,
    },
    /// The file has no usable video, or lacks a constant frame rate or a frame count.
    #[error("cannot read the video properties: {0}")]
    Unreadable(String),
}

/// Runs `program` in `directory` until it ends and returns what it wrote to its standard output.
pub(crate) fn run<I, S>(
    program: &'static str,
    directory: &Path,
    arguments: I,
) -> Result<Vec<u8>, MediaError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = Command::new(program)
        .current_dir(directory)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|source| MediaError::Start { program, source })?;
    if !output.status.success() {
        return Err(MediaError::Failed {
            program,
            message: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(output.stdout)
}

/// Spells `path` so that FFmpeg cannot take it for an option or a network address.
pub(crate) fn file_argument(path: &Path) -> OsString {
    let mut argument = OsString::from("file:");
    argument.push(path);
    argument
}
