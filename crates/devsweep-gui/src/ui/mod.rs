pub mod inspector;
pub mod modals;
pub mod sidebar;
pub mod table;

use crate::state::WorkbenchApp;
use crate::theme::{BG_CANVAS, BG_PANEL, BORDER_SUBTLE};
use egui::{Context, Frame, Margin, Stroke};

pub fn render_workbench(app: &mut WorkbenchApp, ctx: &Context) {
    // Left Sidebar: Scan Roots, Global Caches & Filters
    egui::SidePanel::left("left_sidebar")
        .resizable(true)
        .default_width(250.0)
        .width_range(210.0..=340.0)
        .frame(
            Frame::side_top_panel(&ctx.style())
                .fill(BG_PANEL)
                .inner_margin(Margin::same(12))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            sidebar::render_sidebar(app, ui, ctx);
        });

    // Right Inspector: Artifact Overview & Interactive Transitive Dependency Tree
    if app.inspector_open {
        egui::SidePanel::right("right_inspector")
            .resizable(true)
            .default_width(370.0)
            .width_range(290.0..=560.0)
            .frame(
                Frame::side_top_panel(&ctx.style())
                    .fill(BG_PANEL)
                    .inner_margin(Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                inspector::render_inspector(app, ui);
            });
    }

    // Center Workspace: Action Bar, Breakdown Bar & Virtualized Artifact Table
    egui::CentralPanel::default()
        .frame(
            Frame::central_panel(&ctx.style())
                .fill(BG_CANVAS)
                .inner_margin(Margin::same(14)),
        )
        .show(ctx, |ui| {
            table::render_center(app, ui, ctx);
        });

    // Overlays
    if app.show_confirm_modal {
        modals::render_confirm_modal(app, ctx);
    }
    if app.clean_worker.is_some() {
        modals::render_cleaning_modal(app, ctx);
    }
}
