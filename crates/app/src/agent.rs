//! Connects the MCP server to the open window and to FFmpeg.

use std::path::{Path, PathBuf};

use rushes_domain::{Grade, Media};
use rushes_engine::{LutLibrary, Request, Snapshot};
use rushes_mcp::Window;

use crate::{link, luts::Library};

pub(crate) struct OpenWindow {
    pub(crate) address: PathBuf,
    pub(crate) luts: Library,
}

impl Window for OpenWindow {
    fn ask(&self, request: Request) -> Result<(PathBuf, Snapshot), String> {
        link::ask(&self.address, &request).map_err(|error| format!("{error:#}"))
    }

    fn picture(
        &self,
        project_file: &Path,
        media: &Media,
        grade: &Grade,
        frame: u64,
        size: (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let folder = project_file.parent().unwrap_or(project_file);
        rushes_media::still_jpeg(folder, media, grade, frame, size)
            .map_err(|error| error.to_string())
    }

    fn luts(&self) -> &dyn LutLibrary {
        &self.luts
    }
}
