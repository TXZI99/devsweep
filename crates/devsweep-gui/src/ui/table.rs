use crate::state::{SortColumn, WorkbenchApp};
use crate::theme::{
    ecosystem_color, size_color, ACCENT, BG_PANEL, BG_SURFACE, BORDER_SUBTLE, DANGER, SUCCESS,
    TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, WARNING,
};
use devsweep_core::cleaner::DeleteMode;
use devsweep_core::rules::{format_size, ArtifactKind};
use egui::{Color32, Context, CornerRadius, RichText, Sense, Stroke, Ui};
use egui_extras::{Column, TableBuilder};

pub fn render_center(app: &mut WorkbenchApp, ui: &mut Ui, ctx: &Context) {
    render_top_toolbar(app, ui, ctx);
    ui.add_space(8.0);

    // Optional status banner
    if let Some(ref banner) = app.status_banner {
        let mut dismiss = false;
        let accent = if banner.is_error { DANGER } else { SUCCESS };
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(
                accent.r(),
                accent.g(),
                accent.b(),
                22,
            ))
            .stroke(Stroke::new(1.0_f32, accent))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&banner.message)
                            .size(12.5)
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("x").monospace()).frame(false))
                            .clicked()
                        {
                            dismiss = true;
                        }
                    });
                });
            });
        if dismiss {
            app.status_banner = None;
        }
        ui.add_space(8.0);
    }

    // Cached Proportional Ecosystem Disk Breakdown bar
    render_breakdown_bar(app, ui);
    ui.add_space(8.0);

    // Filter + bulk selection strip
    render_table_controls(app, ui);
    ui.add_space(6.0);

    // Main virtualized artifact table
    render_artifact_table(app, ui, ctx);
}

fn render_top_toolbar(app: &mut WorkbenchApp, ui: &mut Ui, ctx: &Context) {
    let is_scanning = app.scan_worker.is_some();
    let is_cleaning = app.clean_worker.is_some();
    let sel_count = app.cached_selected_count;
    let sel_bytes = app.cached_selected_bytes;

    egui::Frame::new()
        .fill(BG_PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            // Row 1: Action controls (Scan/Cancel on left; Mode + Clean + Inspector on right)
            ui.horizontal(|ui| {
                if is_scanning {
                    let cancel_btn = egui::Button::new(
                        RichText::new("Cancel Scan").strong().color(Color32::WHITE),
                    )
                    .fill(DANGER)
                    .corner_radius(CornerRadius::same(4));
                    if ui.add(cancel_btn).clicked() {
                        app.cancel_scan();
                    }
                    ui.spinner();
                } else {
                    let scan_btn =
                        egui::Button::new(RichText::new("Scan").strong().color(Color32::WHITE))
                            .fill(ACCENT)
                            .corner_radius(CornerRadius::same(4));
                    if ui.add_enabled(!is_cleaning, scan_btn).clicked() {
                        app.start_scan(ctx);
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let insp_label = if app.inspector_open {
                        "Inspector >"
                    } else {
                        "< Inspector"
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(insp_label).size(11.5).color(TEXT_MUTED),
                            )
                            .fill(BG_SURFACE)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
                        )
                        .clicked()
                    {
                        app.inspector_open = !app.inspector_open;
                    }

                    let clean_fill = match app.config.default_delete_mode {
                        DeleteMode::Trash => Color32::from_rgb(38, 128, 66),
                        DeleteMode::Permanent => DANGER,
                        DeleteMode::DryRun => Color32::from_rgb(168, 124, 24),
                    };
                    let clean_label = if sel_count > 0 {
                        format!("Clean ({sel_count})")
                    } else {
                        "Clean".to_string()
                    };
                    let clean_btn = egui::Button::new(
                        RichText::new(clean_label).strong().color(Color32::WHITE),
                    )
                    .fill(clean_fill)
                    .corner_radius(CornerRadius::same(4));
                    if ui
                        .add_enabled(sel_count > 0 && !is_scanning && !is_cleaning, clean_btn)
                        .clicked()
                    {
                        app.show_confirm_modal = true;
                    }

                    ui.add_space(4.0);
                    let mut mode_changed = false;
                    for mode in [DeleteMode::DryRun, DeleteMode::Permanent, DeleteMode::Trash] {
                        let selected = app.config.default_delete_mode == mode;
                        let mode_color = match mode {
                            DeleteMode::Trash => SUCCESS,
                            DeleteMode::Permanent => DANGER,
                            DeleteMode::DryRun => WARNING,
                        };
                        let btn = egui::Button::new(
                            RichText::new(mode.label()).size(11.5).color(if selected {
                                mode_color
                            } else {
                                TEXT_MUTED
                            }),
                        )
                        .fill(if selected {
                            Color32::from_rgba_unmultiplied(
                                mode_color.r(),
                                mode_color.g(),
                                mode_color.b(),
                                28,
                            )
                        } else {
                            BG_SURFACE
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if selected { mode_color } else { BORDER_SUBTLE },
                        ));
                        if ui.add(btn).clicked() {
                            app.config.default_delete_mode = mode;
                            mode_changed = true;
                        }
                    }
                    if mode_changed {
                        app.save_config();
                    }
                });
            });

            // Row 2: Telemetry / KPI strip (wraps cleanly at any window width, zero overlap)
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if let Some(ref w) = app.scan_worker {
                    ui.label(
                        RichText::new(format!(
                            "Scanning... {} dirs  ·  {} items  ·  {}",
                            w.dirs_scanned,
                            w.artifacts_found,
                            format_size(w.total_bytes)
                        ))
                        .monospace()
                        .size(11.5)
                        .color(ACCENT),
                    );
                } else {
                    kpi_chip(
                        ui,
                        "RECLAIMABLE",
                        &format_size(app.cached_reclaimable),
                        WARNING,
                    );
                    kpi_chip(
                        ui,
                        "SELECTED",
                        &format!("{} ({sel_count})", format_size(sel_bytes)),
                        ACCENT,
                    );
                    if app.total_freed_bytes > 0 {
                        kpi_chip(ui, "FREED", &format_size(app.total_freed_bytes), SUCCESS);
                    }
                    if let Some(elapsed) = app.last_scan_elapsed {
                        ui.label(
                            RichText::new(format!(
                                "{:.2}s · {} dirs",
                                elapsed.as_secs_f64(),
                                app.last_scan_dirs
                            ))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_FAINT),
                        );
                    }
                }
            });
        });
}

fn kpi_chip(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(
            RichText::new(label)
                .size(10.5)
                .monospace()
                .color(TEXT_FAINT),
        );
        ui.label(
            RichText::new(value)
                .size(12.5)
                .monospace()
                .strong()
                .color(color),
        );
    });
    ui.add_space(6.0);
}

fn render_breakdown_bar(app: &WorkbenchApp, ui: &mut Ui) {
    let total = app.cached_reclaimable;
    if total == 0 || app.cached_breakdown.is_empty() {
        return;
    }

    let desired_size = egui::vec2(ui.available_width(), 8.0);
    let (rect, response) = ui.allocate_exact_size(desired_size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), BG_SURFACE);

    let mut x = rect.left();
    for &(eco, bytes) in &app.cached_breakdown {
        let frac = bytes as f32 / total as f32;
        let w = (rect.width() * frac).max(2.0);
        let seg_rect = egui::Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2((x + w).min(rect.right()), rect.bottom()),
        );
        painter.rect_filled(seg_rect, CornerRadius::ZERO, ecosystem_color(eco));
        x += w;
    }

    if response.hovered() {
        response.on_hover_ui(|ui| {
            ui.label(RichText::new("Reclaimable Breakdown").strong().size(12.0));
            ui.add_space(4.0);
            for &(eco, bytes) in &app.cached_breakdown {
                let pct = (bytes as f64 / total as f64) * 100.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("■").color(ecosystem_color(eco)));
                    ui.label(format!("{:<10}", eco.label()));
                    ui.label(
                        RichText::new(format!("{:>10}  ({pct:.1}%)", format_size(bytes)))
                            .monospace(),
                    );
                });
            }
        });
    }
}

fn render_table_controls(app: &mut WorkbenchApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        let search_w = (ui.available_width() - 370.0).clamp(150.0, 260.0);
        let search = ui.add(
            egui::TextEdit::singleline(&mut app.search_query)
                .desired_width(search_w)
                .hint_text("Filter path, project, ecosystem..."),
        );
        if search.changed() {
            app.rebuild_view();
        }
        if !app.search_query.is_empty()
            && ui
                .add(egui::Button::new(RichText::new("Clear").size(11.5)).frame(false))
                .clicked()
        {
            app.search_query.clear();
            app.rebuild_view();
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new("Clear Sel").size(11.5).color(TEXT_MUTED))
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
                )
                .clicked()
            {
                app.clear_selection();
            }
            if ui
                .add(
                    egui::Button::new(
                        RichText::new("Select Stale >=30d")
                            .size(11.5)
                            .color(SUCCESS),
                    )
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
                )
                .clicked()
            {
                app.select_stale_visible(30);
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("Select All").size(11.5).color(TEXT_PRIMARY))
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
                )
                .clicked()
            {
                app.select_all_visible();
            }

            ui.label(
                RichText::new(format!(
                    "{} / {} items",
                    app.filtered_indices.len(),
                    app.artifacts.len()
                ))
                .monospace()
                .size(11.5)
                .color(TEXT_FAINT),
            );
        });
    });
}

fn render_artifact_table(app: &mut WorkbenchApp, ui: &mut Ui, ctx: &Context) {
    if app.filtered_indices.is_empty() {
        egui::Frame::new()
            .fill(BG_PANEL)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(egui::Margin::same(32))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    if app.scan_worker.is_some() {
                        ui.label(
                            RichText::new("Scanning filesystem in parallel...")
                                .size(14.0)
                                .color(ACCENT),
                        );
                    } else if app.artifacts.is_empty() {
                        ui.label(
                            RichText::new("Ready to scan")
                                .size(15.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Add project folders from the left sidebar (or keep Global Dev Caches enabled) and click Scan.",
                            )
                            .size(12.5)
                            .color(TEXT_MUTED),
                        );
                    } else {
                        ui.label(
                            RichText::new("No artifacts match your active filters.")
                                .size(13.5)
                                .color(TEXT_MUTED),
                        );
                    }
                });
            });
        return;
    }

    let max_size = app.cached_max_size.max(1);
    let mut sort_clicked: Option<SortColumn> = None;
    let mut inspect_clicked: Option<usize> = None;
    let mut toggle_selection: Option<(std::path::PathBuf, bool)> = None;

    egui::Frame::new()
        .fill(BG_PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            let table = TableBuilder::new(ui)
                .striped(false)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .sense(Sense::click())
                .column(Column::exact(28.0))
                .column(Column::initial(84.0).at_least(70.0))
                .column(Column::initial(54.0).at_least(48.0))
                .column(Column::initial(165.0).at_least(110.0))
                .column(Column::initial(125.0).at_least(100.0))
                .column(Column::initial(74.0).at_least(60.0))
                .column(Column::remainder().at_least(150.0));

            let current_sort = app.sort_col;
            let sort_desc = app.sort_desc;

            table
                .header(26.0, |mut header| {
                    header.col(|_ui| {});
                    header.col(|ui| {
                        if sort_header_btn(
                            ui,
                            "Ecosystem",
                            SortColumn::Ecosystem,
                            current_sort,
                            sort_desc,
                        ) {
                            sort_clicked = Some(SortColumn::Ecosystem);
                        }
                    });
                    header.col(|ui| {
                        ui.label(RichText::new("Type").size(11.5).strong().color(TEXT_MUTED));
                    });
                    header.col(|ui| {
                        if sort_header_btn(
                            ui,
                            "Project / Cache",
                            SortColumn::Name,
                            current_sort,
                            sort_desc,
                        ) {
                            sort_clicked = Some(SortColumn::Name);
                        }
                    });
                    header.col(|ui| {
                        if sort_header_btn(ui, "Size", SortColumn::Size, current_sort, sort_desc) {
                            sort_clicked = Some(SortColumn::Size);
                        }
                    });
                    header.col(|ui| {
                        if sort_header_btn(ui, "Age", SortColumn::Age, current_sort, sort_desc) {
                            sort_clicked = Some(SortColumn::Age);
                        }
                    });
                    header.col(|ui| {
                        ui.label(RichText::new("Path").size(11.5).strong().color(TEXT_MUTED));
                    });
                })
                .body(|body| {
                    let row_count = app.filtered_indices.len();
                    body.rows(28.0, row_count, |mut row| {
                        let row_idx = row.index();
                        let art_idx = app.filtered_indices[row_idx];
                        let artifact = &app.artifacts[art_idx];
                        let row_cache = &app.row_caches[art_idx];
                        let is_inspected = app.inspected_path.as_ref() == Some(&artifact.path);

                        row.set_selected(is_inspected);

                        // Col 0: Selection checkbox
                        row.col(|ui| {
                            let mut checked = app.selected_paths.contains(&artifact.path);
                            if ui.checkbox(&mut checked, "").changed() {
                                toggle_selection = Some((artifact.path.clone(), checked));
                            }
                        });

                        // Col 1: Ecosystem pill
                        row.col(|ui| {
                            let col = ecosystem_color(artifact.ecosystem);
                            egui::Frame::new()
                                .fill(Color32::from_rgba_unmultiplied(
                                    col.r(),
                                    col.g(),
                                    col.b(),
                                    28,
                                ))
                                .corner_radius(CornerRadius::same(3))
                                .inner_margin(egui::Margin::symmetric(6, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(artifact.ecosystem.label())
                                            .size(11.5)
                                            .strong()
                                            .color(col),
                                    );
                                });
                        });

                        // Col 2: Type pill
                        row.col(|ui| {
                            let (txt, col) = match artifact.kind {
                                ArtifactKind::ProjectArtifact => ("PROJ", TEXT_MUTED),
                                ArtifactKind::GlobalCache => ("CACHE", ACCENT),
                            };
                            ui.label(RichText::new(txt).monospace().size(10.5).color(col));
                        });

                        // Col 3: Project or Cache name
                        row.col(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&artifact.project_name)
                                        .size(12.5)
                                        .color(TEXT_PRIMARY),
                                )
                                .truncate(),
                            );
                        });

                        // Col 4: Preformatted Size + subtle proportional bar
                        row.col(|ui| {
                            let rect = ui.available_rect_before_wrap();
                            let frac =
                                (artifact.size_bytes as f32 / max_size as f32).clamp(0.02, 1.0);
                            let sc = size_color(artifact.size_bytes);
                            let bar_rect = egui::Rect::from_min_max(
                                egui::pos2(rect.left(), rect.bottom() - 3.0),
                                egui::pos2(rect.left() + rect.width() * frac, rect.bottom() - 1.0),
                            );
                            ui.painter().rect_filled(
                                bar_rect,
                                CornerRadius::same(1),
                                Color32::from_rgba_unmultiplied(sc.r(), sc.g(), sc.b(), 130),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(&row_cache.size_str)
                                            .monospace()
                                            .size(12.0)
                                            .color(sc),
                                    );
                                },
                            );
                        });

                        // Col 5: Preformatted Age
                        row.col(|ui| {
                            let age_col = if artifact.age_days >= 30 {
                                SUCCESS
                            } else {
                                TEXT_MUTED
                            };
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(&row_cache.age_str)
                                            .monospace()
                                            .size(11.5)
                                            .color(age_col),
                                    );
                                },
                            );
                        });

                        // Col 6: Preformatted Path
                        row.col(|ui| {
                            let lbl = ui.add(
                                egui::Label::new(
                                    RichText::new(&row_cache.path_str)
                                        .monospace()
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                )
                                .truncate(),
                            );
                            if lbl.hovered() {
                                lbl.on_hover_text(&row_cache.path_str);
                            }
                        });

                        if row.response().clicked() {
                            inspect_clicked = Some(art_idx);
                        }
                    });
                });
        });

    if let Some((path, selected)) = toggle_selection {
        app.toggle_select_path(path, selected);
    }

    if let Some(col) = sort_clicked {
        app.set_sort(col);
    }

    if let Some(art_idx) = inspect_clicked {
        app.inspect_artifact(art_idx, ctx);
    }
}

fn sort_header_btn(
    ui: &mut Ui,
    label: &str,
    col: SortColumn,
    active: SortColumn,
    desc: bool,
) -> bool {
    let suffix = if active == col {
        if desc {
            " v"
        } else {
            " ^"
        }
    } else {
        ""
    };
    let color = if active == col { ACCENT } else { TEXT_MUTED };
    ui.add(
        egui::Button::new(
            RichText::new(format!("{label}{suffix}"))
                .size(11.5)
                .strong()
                .color(color),
        )
        .frame(false),
    )
    .clicked()
}
