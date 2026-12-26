//! The editor window. It shows a project and turns clicks into [`rushes_engine::Edit`]s.
//!
//! Reading pictures, playing and saving are given by the caller, so this crate does no I/O.

mod light;
mod look;
mod panels;
mod player;
mod stills;
mod theme;
mod timeline;
mod view;

use eframe::egui;
use rushes_domain::Project;

pub use player::{Player, PlayerPicture, PlayerStatus};
pub use stills::{LoadStill, StillRequest};
pub use view::{ChooseLut, EditorView, Listen, SaveProject, Services, Wake};

/// Opens the window and returns once it is closed.
///
/// # Errors
/// Returns an error when the system cannot open a window.
pub fn run(title: &str, project: Project, services: Services) -> eframe::Result {
    let title = title.to_owned();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("{title} - rushes"))
            .with_inner_size([1360.0, 880.0])
            .with_min_inner_size([980.0, 640.0])
            // On macOS, the glass goes up to the top of the window, behind its three buttons.
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false),
        ..Default::default()
    };
    eframe::run_native(
        "rushes",
        options,
        Box::new(move |context| {
            let view = EditorView::new(&context.egui_ctx, &title, project, services);
            Ok(Box::new(Window(view)))
        }),
    )
}

struct Window(EditorView);

impl eframe::App for Window {
    fn logic(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.0.answer_requests(context);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.show(ui);
    }
}
