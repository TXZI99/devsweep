#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used)]

mod icon;
mod state;
mod theme;
mod ui;

use eframe::egui;
use state::WorkbenchApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("devsweep — Developer Disk & Dependency Workbench")
            .with_icon(icon::app_window_icon())
            .with_inner_size([1340.0, 820.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "devsweep",
        options,
        Box::new(|cc| {
            theme::apply_theme(&cc.egui_ctx);
            Ok(Box::new(WorkbenchApp::new()))
        }),
    )
}
