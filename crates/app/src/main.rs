//! The `rushes` binary: command line and the only place where concrete types are wired together.

use clap::{CommandFactory, Parser};

/// AI-assisted video editor.
#[derive(Debug, Parser)]
#[command(name = "rushes", version)]
struct Cli {}

fn main() -> std::io::Result<()> {
    let Cli {} = Cli::parse();
    Cli::command().print_help()
}
