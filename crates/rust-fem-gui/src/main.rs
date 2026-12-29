use eframe::egui;

use rust_fem_gui::app::AppState;
use rust_fem_gui::theme;
use rust_fem_gui::ui;
use rust_fem_gui::viewport;

struct PrePostApp {
    state: AppState,
}

impl PrePostApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        if let Some(render_state) = cc.wgpu_render_state.as_ref() {
            viewport::install_gpu(render_state);
        }
        let state = AppState::new();
        rust_fem_gui::fonts::install(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, state.theme_preference());
        Self { state }
    }
}

impl eframe::App for PrePostApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|input| input.viewport().close_requested())
            && self.state.is_dirty()
            && !self.state.close_approved()
        {
            self.state.request_close();
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui::show(&mut self.state, ui);
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(ui::DEFAULT_WINDOW_SIZE)
            .with_min_inner_size(ui::MIN_WINDOW_SIZE),
        depth_buffer: viewport::DEPTH_BUFFER_BITS,
        multisampling: viewport::MULTISAMPLING,
        ..Default::default()
    };
    eframe::run_native(
        "rust-fem Pre/Post",
        options,
        Box::new(|cc| Ok(Box::new(PrePostApp::new(cc)))),
    )
}
