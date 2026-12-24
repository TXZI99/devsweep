use crate::state::WorkbenchApp;
use crate::theme::{
    ACCENT, BG_CANVAS, BG_SURFACE, BORDER_SUBTLE, DANGER, SUCCESS, TEXT_MUTED, TEXT_PRIMARY,
    WARNING,
};
use devsweep_core::cleaner::DeleteMode;
use devsweep_core::rules::format_size;
use egui::{Align2, Color32, Context, CornerRadius, RichText, Stroke};

pub fn render_confirm_modal(app: &mut WorkbenchApp, ctx: &Context) {
    let count = app.cached_selected_count;
    let bytes = app.cached_selected_bytes;
    let mode = app.config.default_delete_mode;

    let (title, accent, summary_verb) = match mode {
        DeleteMode::Trash => (
            "Confirm Move to Trash",
            SUCCESS,
            "Move these directories to your OS Recycle Bin / Trash?",
        ),
        DeleteMode::Permanent => (
            "Confirm Permanent Deletion",
            DANGER,
            "PERMANENTLY DELETE these directories? This cannot be undone.",
        ),
        DeleteMode::DryRun => (
            "Confirm Dry-Run Simulation",
            WARNING,
            "Simulate cleaning these directories (no files will be deleted)?",
        ),
    };

    let selected_indices: Vec<usize> = app
        .artifacts
        .iter()
        .enumerate()
        .filter(|(_, a)| app.selected_paths.contains(&a.path))
        .map(|(i, _)| i)
        .collect();

    let mut confirm = false;
    let mut cancel = false;

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .fixed_size([540.0, 360.0])
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.5_f32, accent)),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new(summary_verb)
                    .strong()
                    .size(13.5)
                    .color(accent),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Items:").color(TEXT_MUTED));
                ui.label(RichText::new(format!("{count}")).monospace().strong());
                ui.add_space(16.0);
                ui.label(RichText::new("Space to reclaim:").color(TEXT_MUTED));
                ui.label(
                    RichText::new(format_size(bytes))
                        .monospace()
                        .strong()
                        .color(WARNING),
                );
            });

            ui.add_space(8.0);
            egui::Frame::new()
                .fill(BG_CANVAS)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(190.0).show_rows(
                        ui,
                        18.0,
                        selected_indices.len(),
                        |ui, range| {
                            for idx in range {
                                let cache = &app.row_caches[selected_indices[idx]];
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{:>10}", cache.size_str))
                                            .monospace()
                                            .size(11.5)
                                            .color(WARNING),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&cache.path_str)
                                                .monospace()
                                                .size(11.5)
                                                .color(TEXT_PRIMARY),
                                        )
                                        .truncate(),
                                    );
                                });
                            }
                        },
                    );
                });

            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let confirm_btn = egui::Button::new(
                    RichText::new(format!("Confirm ({})", mode.label()))
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(accent);
                if ui.add(confirm_btn).clicked() {
                    confirm = true;
                }
                if ui
                    .add(
                        egui::Button::new("Cancel")
                            .fill(BG_CANVAS)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
                    )
                    .clicked()
                {
                    cancel = true;
                }
            });
        });

    if confirm {
        app.start_clean(ctx);
    } else if cancel {
        app.show_confirm_modal = false;
    }
}

pub fn render_cleaning_modal(app: &mut WorkbenchApp, ctx: &Context) {
    let mut cancel = false;
    if let Some(ref worker) = app.clean_worker {
        let progress = if worker.total > 0 {
            worker.completed as f32 / worker.total as f32
        } else {
            0.0
        };

        egui::Window::new("Cleaning in progress")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([460.0, 155.0])
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, ACCENT)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(format!(
                            "Processed {} / {}  —  Freed {}",
                            worker.completed,
                            worker.total,
                            format_size(worker.freed_bytes)
                        ))
                        .monospace()
                        .size(12.5),
                    );
                });
                ui.add_space(8.0);
                ui.add(egui::ProgressBar::new(progress).show_percentage());
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(worker.current_path.display().to_string())
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                    )
                    .truncate(),
                );
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Cancel").color(DANGER))
                                .fill(BG_CANVAS)
                                .stroke(Stroke::new(1.0_f32, DANGER)),
                        )
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });
    }

    if cancel {
        app.cancel_clean();
    }
}
