//! Use cases of rushes. The GUI and the MCP server both change a project through this crate.

mod edit;
mod editor;
mod remote;

pub use edit::{Edit, EditError};
pub use editor::Editor;
pub use remote::{Incoming, Reply, Request, Snapshot};
