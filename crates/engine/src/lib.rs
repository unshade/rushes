//! Use cases of rushes. The GUI and the MCP server both change a project through this crate.

mod edit;
mod editor;

pub use edit::{Edit, EditError};
pub use editor::Editor;
