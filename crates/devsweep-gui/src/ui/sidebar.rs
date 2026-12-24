use crate::state::WorkbenchApp;
use crate::theme::{
    ecosystem_color, ACCENT, BG_SURFACE, BORDER_SUBTLE, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY,
};
use devsweep_core::rules::{clean_path_display, Ecosystem};
use egui::{Color32, Context, CornerRadius, RichText, Stroke, Ui};

const MIN_SIZE_PRESETS: &[(&str, u64)] = &[
    ("Any size", 0),
    (">= 10 MB", 10 * 1024 * 1024),
    (">= 50 MB", 50 * 1024 * 1024),
    (">= 100 MB", 100 * 1024 * 1024),
    (">= 500 MB", 500 * 1024 * 1024),
    (">= 1 GB", 1024 * 1024 * 1024),
];

pub fn render_sidebar(app: &mut WorkbenchApp, ui: &mut Ui, _ctx: &Context) {
    // Brand header
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("devsweep")
                .strong()
                .size(16.0)
                .color(TEXT_PRIMARY),
        );
        ui.label(
            RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                .monospace()
                .size(11.0)
                .color(TEXT_FAINT),
        );
    });
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(8.0);

    egui::ScrollArea::vertical()
        .id_salt("sidebar_scroll")
        .show(ui, |ui| {
            // Section 1: Scan Folders
            ui.horizontal(|ui| {
                section_heading(ui, "SCAN FOLDERS");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let busy = app.scan_worker.is_some() || app.clean_worker.is_some();
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(RichText::new("+ Add").size(11.5).color(ACCENT))
                                .fill(BG_SURFACE)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
                        )
                        .clicked()
                    {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            app.add_scan_root(folder);
                        }
                    }
                });
            });
            ui.add_space(4.0);

            if app.config.scan_roots.is_empty() {
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "No folders configured yet.\nClick '+ Add' to pick your project directories.",
                            )
                            .size(11.5)
                            .color(TEXT_MUTED),
                        );
                    });
            } else {
                let mut remove_idx = None;
                let mut changed = false;

                for (idx, root) in app.config.scan_roots.iter_mut().enumerate() {
                    let full_path = clean_path_display(&root.path);
                    let folder_name = root
                        .path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(ToString::to_string)
                        .unwrap_or_else(|| full_path.clone());

                    egui::Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut root.enabled, "").changed() {
                                    changed = true;
                                }
                                let lbl = ui.add(
                                    egui::Label::new(
                                        RichText::new(&folder_name)
                                            .size(12.5)
                                            .color(if root.enabled {
                                                TEXT_PRIMARY
                                            } else {
                                                TEXT_FAINT
                                            }),
                                    )
                                    .truncate(),
                                );
                                lbl.on_hover_text(&full_path);

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("x")
                                                        .monospace()
                                                        .size(11.0)
                                                        .color(TEXT_MUTED),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text("Remove folder")
                                            .clicked()
                                        {
                                            remove_idx = Some(idx);
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(3.0);
                }

                if let Some(idx) = remove_idx {
                    app.remove_scan_root(idx);
                } else if changed {
                    app.save_config();
                }
            }

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(10.0);

            // Section 2: Global Developer Caches
            section_heading(ui, "GLOBAL DEV CACHES");
            ui.add_space(4.0);
            if ui
                .checkbox(
                    &mut app.config.include_global_caches,
                    RichText::new("Include Global Caches").size(12.5),
                )
                .changed()
            {
                app.save_config();
            }
            ui.label(
                RichText::new("Cargo, npm, pnpm, yarn, pip, uv, Gradle, Maven, NuGet, Go mod cache")
                    .size(11.0)
                    .color(TEXT_FAINT),
            );

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(10.0);

            // Section 3: Live Filters
            section_heading(ui, "FILTERS");
            ui.add_space(6.0);

            let current_min_label = MIN_SIZE_PRESETS
                .iter()
                .find(|&&(_, v)| v == app.config.min_size_bytes)
                .map_or("Custom", |&(l, _)| l);

            let mut filter_changed = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Min Size").size(12.0).color(TEXT_MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("min_size_combo")
                        .width(110.0)
                        .selected_text(current_min_label)
                        .show_ui(ui, |ui| {
                            for &(label, bytes) in MIN_SIZE_PRESETS {
                                if ui
                                    .selectable_value(&mut app.config.min_size_bytes, bytes, label)
                                    .changed()
                                {
                                    filter_changed = true;
                                }
                            }
                        });
                });
            });

            if ui
                .checkbox(
                    &mut app.config.stale_only_30d,
                    RichText::new("Stale projects only (>= 30d)").size(12.0),
                )
                .changed()
            {
                filter_changed = true;
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Ecosystems").size(12.0).color(TEXT_MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("None").size(11.0).color(TEXT_MUTED))
                                .frame(false),
                        )
                        .clicked()
                    {
                        app.enabled_ecosystems.clear();
                        filter_changed = true;
                    }
                    ui.label(RichText::new("/").size(11.0).color(TEXT_FAINT));
                    if ui
                        .add(
                            egui::Button::new(RichText::new("All").size(11.0).color(ACCENT))
                                .frame(false),
                        )
                        .clicked()
                    {
                        app.enabled_ecosystems = Ecosystem::ALL.iter().copied().collect();
                        filter_changed = true;
                    }
                });
            });
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                for &eco in Ecosystem::ALL {
                    let active = app.enabled_ecosystems.contains(&eco);
                    let eco_col = ecosystem_color(eco);
                    let (bg, border, fg) = if active {
                        (
                            Color32::from_rgba_unmultiplied(
                                eco_col.r(),
                                eco_col.g(),
                                eco_col.b(),
                                28,
                            ),
                            eco_col,
                            eco_col,
                        )
                    } else {
                        (BG_SURFACE, BORDER_SUBTLE, TEXT_FAINT)
                    };

                    let btn = egui::Button::new(RichText::new(eco.label()).size(11.0).color(fg))
                        .fill(bg)
                        .stroke(Stroke::new(1.0_f32, border))
                        .corner_radius(CornerRadius::same(3));

                    if ui.add(btn).clicked() {
                        if active {
                            app.enabled_ecosystems.remove(&eco);
                        } else {
                            app.enabled_ecosystems.insert(eco);
                        }
                        filter_changed = true;
                    }
                }
            });

            if filter_changed {
                app.save_config();
                app.rebuild_view();
            }
        });
}

fn section_heading(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(10.5)
            .strong()
            .color(TEXT_MUTED)
            .monospace(),
    );
}
