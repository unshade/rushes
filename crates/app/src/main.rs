//! The `rushes` binary: command line and the only place where concrete types are wired together.

mod agent;
mod link;
mod luts;
mod player;
mod project_file;

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Context;
use clap::{Parser, Subcommand};
use project_file::ProjectFile;
use rushes_domain::TimelineId;
use rushes_media::RenderRequest;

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
    /// Let an AI agent see and edit the project open in the window (MCP server on stdin/stdout).
    Mcp,
    /// Open a project in the editor window.
    Open {
        /// Project file (JSON).
        project: PathBuf,
    },
    /// Print the size, frame rate and length of video files.
    Probe {
        /// Video files.
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Render a timeline to a new MP4 file.
    Render {
        /// Project file (JSON).
        project: PathBuf,
        /// Name of the timeline.
        timeline: String,
        /// File to create. An existing file is never overwritten.
        output: PathBuf,
        /// Longest side in pixels, for a quicker and lighter preview.
        #[arg(long, value_name = "PIXELS")]
        max_side: Option<u32>,
    },
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::Check { project } => check(&project, &mut io::stdout().lock()),
        Command::Mcp => mcp(),
        Command::Open { project } => open(&project),
        Command::Probe { files } => probe(&files, &mut io::stdout().lock()),
        Command::Render {
            project,
            timeline,
            output,
            max_side,
        } => render(&project, timeline, &output, max_side),
    }
}

fn probe(files: &[PathBuf], out: &mut impl Write) -> anyhow::Result<()> {
    for file in files {
        let info = rushes_media::probe(file)
            .with_context(|| format!("cannot probe {}", file.display()))?;
        writeln!(
            out,
            "{}: {}x{}, {}/{} fps, {} frames",
            file.display(),
            info.width,
            info.height,
            info.rate.numerator(),
            info.rate.denominator(),
            info.frames,
        )?;
    }
    Ok(())
}

fn render(
    path: &Path,
    timeline: String,
    output: &Path,
    max_side: Option<u32>,
) -> anyhow::Result<()> {
    let (file, project) = ProjectFile::open(path)?;
    let request = RenderRequest {
        project: &project,
        base: file.folder(),
        timeline: &TimelineId(timeline),
        output,
        max_side,
    };
    let mut log = io::stderr().lock();
    rushes_media::render(&request, |done, total| {
        // Losing a progress message must not stop a render.
        let _ = writeln!(log, "clips rendered: {done}/{total}");
    })?;
    writeln!(io::stdout(), "{}", output.display())?;
    Ok(())
}

fn check(path: &Path, out: &mut impl Write) -> anyhow::Result<()> {
    let (_, project) = ProjectFile::open(path)?;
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

fn mcp() -> anyhow::Result<()> {
    let window = agent::OpenWindow {
        address: link::address()?,
        luts: luts::Library::open()?,
    };
    rushes_mcp::serve(window).map_err(|error| anyhow::anyhow!(error))
}

fn open(path: &Path) -> anyhow::Result<()> {
    let (mut file, project) = ProjectFile::open(path)?;
    let folder = file.folder().to_owned();
    let player = player::open(&file)?;
    let project_file = file.path().to_owned();
    let services = rushes_gui::Services {
        luts: Box::new(luts::Library::open()?),
        choose_lut: Box::new(|| {
            rfd::FileDialog::new()
                .set_title("Install a LUT")
                .add_filter("LUT", &["cube", "CUBE"])
                .pick_file()
        }),
        folder: file.folder().to_owned(),
        listen: Box::new(move |wake| {
            link::address()
                .and_then(|address| link::listen(&address, project_file, wake))
                .map_err(|error| format!("{error:#}"))
        }),
        player: Box::new(player),
        load: Box::new(move |request| {
            rushes_media::still(
                &folder,
                &request.media,
                &request.grade,
                request.frame,
                request.size,
            )
            .map_err(|error| error.to_string())
        }),
        save: Box::new(move |project| file.save(project).map_err(|error| format!("{error:#}"))),
    };
    let title = path.file_stem().unwrap_or(path.as_os_str());
    rushes_gui::run(&title.to_string_lossy(), project, services).context("cannot open the window")
}
