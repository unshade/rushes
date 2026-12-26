//! Use cases of rushes. The GUI and the MCP server both change a project through this crate.

mod edit;
mod editor;
mod library;
mod remote;

pub use edit::{Edit, EditError, LookChange, LutChoice};
pub use editor::Editor;
pub use library::{LutLibrary, camera_lut, provide_lut};
pub use remote::{Incoming, Reply, Request, Snapshot};
