//! The `rushes` binary: command line and the only place where concrete types are wired together.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Context;
use clap::{Parser, Subcommand};
use rushes_domain::Project;

/// AI-assisted video editor.
#[derive(Debug, Parser)]
#[command(name = "rushes", version, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check a project file and summarise its timelines. Nothing is modified.
    Check {
        /// Project file (JSON).
        project: PathBuf,
    },
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::Check { project } => check(&project, &mut io::stdout().lock()),
    }
}

fn check(path: &Path, out: &mut impl Write) -> anyhow::Result<()> {
    let project = read_project(path)?;
    for (id, timeline) in &project.data().timelines {
        let frames = timeline.frames();
        let nanos = timeline
            .rate
            .start_of(frames)
            .context("timeline is too long to measure")?;
        writeln!(
            out,
            "{}: {}x{}, {} clips, {frames} frames, {:.3} s",
            id.0,
            timeline.width,
            timeline.height,
            timeline.clips.len(),
            Duration::from_nanos(nanos).as_secs_f64(),
        )?;
    }
    Ok(())
}

fn read_project(path: &Path) -> anyhow::Result<Project> {
    let text =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("invalid project {}", path.display()))
}
