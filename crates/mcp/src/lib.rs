//! MCP server: lets an AI agent see and edit the project open in the window.
//!
//! It only translates. Edits are made by the window, where the user sees them and can undo them.

mod describe;
mod tools;

use std::{
    error::Error,
    path::{Path, PathBuf},
};

use rmcp::ServiceExt;
use rushes_domain::{Grade, Media};
use rushes_engine::{LutLibrary, Request, Snapshot};

pub use tools::Tools;

/// What the server needs from the outside. Calls may take a while.
pub trait Window: Send + Sync + 'static {
    /// Sends a request to the open window. Returns the project file and the state after it.
    ///
    /// # Errors
    /// Returns an explanation for the agent.
    fn ask(&self, request: Request) -> Result<(PathBuf, Snapshot), String>;

    /// Reads a frame of a source video as a JPEG file.
    ///
    /// # Errors
    /// Returns an explanation for the agent.
    fn picture(
        &self,
        project_file: &Path,
        media: &Media,
        grade: &Grade,
        frame: u64,
        size: (u32, u32),
    ) -> Result<Vec<u8>, String>;

    /// Colour tables installed on this computer.
    fn luts(&self) -> &dyn LutLibrary;
}

/// Serves an agent over the standard input and output, until it leaves.
///
/// # Errors
/// Returns an error when the agent does not speak MCP or the system refuses a thread.
pub fn serve(window: impl Window) -> Result<(), Box<dyn Error + Send + Sync>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let service = Tools::new(window).serve(rmcp::transport::stdio()).await?;
        service.waiting().await?;
        Ok(())
    })
}
