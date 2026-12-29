//! Minnow: a small native window for Docker, built with glowkit.
//!
//! ```text
//! cargo run --release -p minnow
//! ```

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod hub;
mod look;
mod view;

struct App(view::Window);

impl eframe::App for App {
    fn logic(&mut self, _ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.0.hub.update();
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.show(ui);
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("Minnow")
            .with_app_id("minnow")
            .with_icon(look::icon())
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([760.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native("minnow", options, Box::new(|cc| Ok(Box::new(App(view::Window::new(&cc.egui_ctx))))))
}
