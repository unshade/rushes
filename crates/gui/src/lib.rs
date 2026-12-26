//! The editor window. It shows a project and turns clicks into [`rushes_engine::Edit`]s.
//!
//! Reading pictures and saving are functions given by the caller, so this crate does no I/O.

mod stills;
mod timeline;
mod view;

use eframe::egui;
use rushes_domain::Project;

pub use stills::{LoadStill, StillRequest};
pub use view::{EditorView, SaveProject};

/// Opens the window and returns once it is closed.
///
/// # Errors
/// Returns an error when the system cannot open a window.
pub fn run(
    title: &str,
    project: Project,
    load: Box<LoadStill>,
    save: Box<SaveProject>,
) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("{title} - rushes"))
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([800.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "rushes",
        options,
        Box::new(move |context| {
            let view = EditorView::new(&context.egui_ctx, project, load, save);
            Ok(Box::new(Window(view)))
        }),
    )
}

struct Window(EditorView);

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.show(ui);
    }
}
