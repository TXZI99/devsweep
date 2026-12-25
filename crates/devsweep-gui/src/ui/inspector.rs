use crate::state::{DepLoadState, FileViewMode, FsLoadState, InspectorTab, WorkbenchApp};
use crate::theme::{
    ecosystem_color, size_color, ACCENT, BG_SURFACE, BORDER_SUBTLE, SUCCESS, TEXT_FAINT,
    TEXT_MUTED, TEXT_PRIMARY, WARNING,
};
use devsweep_core::fs_tree::FsNodeId;
use devsweep_core::rules::{rebuild_hint, ArtifactKind};
use egui::{Color32, CornerRadius, RichText, Stroke, Ui};
use std::path::Path;
use std::sync::Arc;

const DEP_ROW_HEIGHT: f32 = 20.0;
const FS_ROW_HEIGHT: f32 = 22.0;

pub fn render_inspector(app: &mut WorkbenchApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("INSPECTOR")
                .size(11.0)
                .strong()
                .monospace()
                .color(TEXT_MUTED),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new("x").monospace().color(TEXT_MUTED))
                        .frame(false),
                )
                .clicked()
            {
                app.inspector_open = false;
            }
        });
    });
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(8.0);

    let Some(idx) = app.inspected_index() else {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("No item selected")
                    .size(13.5)
                    .strong()
                    .color(TEXT_MUTED),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Click any row in the table to inspect folder & file sizes and its transitive lockfile dependency tree.",
                )
                .size(12.0)
                .color(TEXT_FAINT),
            );
        });
        return;
    };

    let artifact_path = app.artifacts[idx].path.clone();
    let project_root = app.artifacts[idx].project_root.clone();
    let ecosystem = app.artifacts[idx].ecosystem;
    let kind = app.artifacts[idx].kind;
    let project_name = app.artifacts[idx].project_name.clone();
    let artifact_name = app.artifacts[idx].artifact_name.clone();
    let size_bytes = app.artifacts[idx].size_bytes;
    let file_count = app.artifacts[idx].file_count;
    let age_days = app.artifacts[idx].age_days;
    let size_str = app.row_caches[idx].size_str.clone();
    let age_str = app.row_caches[idx].age_str.clone();
    let path_str = app.row_caches[idx].path_str.clone();

    // Overview Card
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let eco_col = ecosystem_color(ecosystem);
                ui.label(
                    RichText::new(&project_name)
                        .strong()
                        .size(14.5)
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(
                            eco_col.r(),
                            eco_col.g(),
                            eco_col.b(),
                            30,
                        ))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(egui::Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(ecosystem.label())
                                    .size(11.0)
                                    .strong()
                                    .color(eco_col),
                            );
                        });
                });
            });

            ui.add_space(6.0);
            egui::Grid::new("inspector_kv_grid")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    kv_row(ui, "Size", &size_str, size_color(size_bytes));
                    kv_row(ui, "Files", &file_count.to_string(), TEXT_PRIMARY);
                    kv_row(
                        ui,
                        "Last Touched",
                        &age_str,
                        if age_days >= 30 {
                            SUCCESS
                        } else {
                            TEXT_PRIMARY
                        },
                    );
                    kv_row(
                        ui,
                        "Kind",
                        match kind {
                            ArtifactKind::ProjectArtifact => "Project Artifact",
                            ArtifactKind::GlobalCache => "Global Dev Cache",
                        },
                        ACCENT,
                    );
                });

            ui.add_space(6.0);
            ui.label(
                RichText::new(&path_str)
                    .monospace()
                    .size(11.0)
                    .color(TEXT_MUTED),
            );

            ui.add_space(6.0);
            ui.label(
                RichText::new(rebuild_hint(ecosystem, &artifact_name, kind))
                    .size(11.5)
                    .color(SUCCESS),
            );

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Open Folder").size(11.5))
                            .fill(Color32::from_rgb(34, 40, 52))
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
                    )
                    .clicked()
                {
                    let _ = open::that(&artifact_path);
                }
                if kind == ArtifactKind::ProjectArtifact
                    && ui
                        .add(
                            egui::Button::new(RichText::new("Open Project").size(11.5))
                                .fill(Color32::from_rgb(34, 40, 52))
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
                        )
                        .clicked()
                {
                    let _ = open::that(&project_root);
                }
            });
        });

    ui.add_space(10.0);

    // Tab Switcher: Files | Dependencies
    let dep_key = (project_root.clone(), ecosystem);
    let dep_count_label = match app.dep_cache.get(&dep_key) {
        Some(DepLoadState::Ready(g)) if g.total_packages() > 0 => {
            format!("Dependencies ({})", g.total_packages())
        }
        _ => "Dependencies".to_string(),
    };
    let files_count_label = format!("Files ({file_count})");

    ui.horizontal(|ui| {
        tab_button(
            ui,
            &files_count_label,
            app.inspector_tab == InspectorTab::Files,
            || app.inspector_tab = InspectorTab::Files,
        );
        if kind == ArtifactKind::ProjectArtifact {
            tab_button(
                ui,
                &dep_count_label,
                app.inspector_tab == InspectorTab::Dependencies,
                || app.inspector_tab = InspectorTab::Dependencies,
            );
        }
    });
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(6.0);

    match app.inspector_tab {
        InspectorTab::Files => render_files_tab(app, ui, &artifact_path),
        InspectorTab::Dependencies => {
            if kind == ArtifactKind::GlobalCache {
                ui.label(
                    RichText::new(
                        "Global developer caches are shared across projects and do not belong to a single lockfile.",
                    )
                    .size(12.0)
                    .color(TEXT_MUTED),
                );
                return;
            }
            let dep_state = app.dep_cache.get(&dep_key).cloned();
            match dep_state {
                None | Some(DepLoadState::Loading) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Parsing lockfile dependency graph...")
                                .size(12.0)
                                .color(ACCENT),
                        );
                    });
                }
                Some(DepLoadState::Ready(graph)) => {
                    render_virtualized_dep_tree(app, ui, graph);
                }
            }
        }
    }
}

fn tab_button(ui: &mut Ui, label: &str, active: bool, on_click: impl FnOnce()) {
    let (bg, border, fg) = if active {
        (
            Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 30),
            ACCENT,
            TEXT_PRIMARY,
        )
    } else {
        (BG_SURFACE, BORDER_SUBTLE, TEXT_MUTED)
    };
    let btn = egui::Button::new(RichText::new(label).size(11.5).strong().color(fg))
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(4));
    if ui.add(btn).clicked() {
        on_click();
    }
}

fn kv_row(ui: &mut Ui, key: &str, val: &str, val_color: Color32) {
    ui.label(RichText::new(key).size(11.5).color(TEXT_MUTED));
    ui.label(RichText::new(val).monospace().size(12.0).color(val_color));
    ui.end_row();
}

fn render_files_tab(app: &mut WorkbenchApp, ui: &mut Ui, artifact_root: &Path) {
    let fs_state = app.fs_cache.get(artifact_root).cloned();
    let tree = match fs_state {
        None | Some(FsLoadState::Loading) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Measuring files & subfolders...")
                        .size(12.0)
                        .color(ACCENT),
                );
            });
            return;
        }
        Some(FsLoadState::Ready(t)) => t,
    };

    // Sub-mode switcher: [Tree | Largest Files] + Collapse All
    let mut mode_changed = false;
    ui.horizontal(|ui| {
        for (mode, label) in [
            (FileViewMode::Tree, "Tree"),
            (FileViewMode::LargestFiles, "Largest Files"),
        ] {
            let active = app.file_view_mode == mode;
            let btn = egui::Button::new(RichText::new(label).size(11.0).color(if active {
                ACCENT
            } else {
                TEXT_MUTED
            }))
            .fill(if active {
                Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 24)
            } else {
                BG_SURFACE
            })
            .stroke(Stroke::new(
                1.0_f32,
                if active { ACCENT } else { BORDER_SUBTLE },
            ))
            .corner_radius(CornerRadius::same(3));
            if ui.add(btn).clicked() && !active {
                app.file_view_mode = mode;
                mode_changed = true;
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.file_view_mode == FileViewMode::Tree && !app.expanded_fs_nodes.is_empty() {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Collapse All").size(11.0).color(TEXT_MUTED),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    app.collapse_all_fs();
                }
            } else {
                ui.label(
                    RichText::new(format!("{} dirs", tree.total_dirs))
                        .monospace()
                        .size(10.5)
                        .color(TEXT_FAINT),
                );
            }
        });
    });

    if mode_changed {
        app.rebuild_fs_flat_rows();
    }

    ui.add_space(6.0);

    // Search filter
    let mut query_changed = false;
    ui.horizontal(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(&mut app.file_search_query)
                .desired_width((ui.available_width() - 46.0).max(120.0))
                .hint_text("Filter files & folders..."),
        );
        if edit.changed() {
            query_changed = true;
        }
        if !app.file_search_query.is_empty()
            && ui
                .add(egui::Button::new(RichText::new("Clear").size(11.0)).frame(false))
                .clicked()
        {
            app.file_search_query.clear();
            query_changed = true;
        }
    });
    if query_changed {
        app.rebuild_fs_flat_rows();
    }
    ui.add_space(6.0);

    if app.flat_fs_rows.is_empty() {
        let msg = if tree.roots.is_empty() {
            "Directory is empty."
        } else {
            "No files or folders match that filter."
        };
        ui.label(RichText::new(msg).size(12.0).color(TEXT_FAINT));
        return;
    }

    if app.fs_truncated {
        ui.label(
            RichText::new("Showing first 10,000 rows — use filter to narrow down.")
                .size(11.0)
                .color(WARNING),
        );
        ui.add_space(4.0);
    }

    let mut toggle_id: Option<FsNodeId> = None;
    let mut reveal_rel: Option<(String, bool)> = None;
    let total_rows = app.flat_fs_rows.len();

    // Virtualized O(visible_rows) file & folder breakdown list
    egui::ScrollArea::vertical()
        .id_salt("fs_tree_virtual_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, FS_ROW_HEIGHT, total_rows, |ui, row_range| {
            let avail_w = ui.available_width();
            for row_idx in row_range {
                let row = &app.flat_fs_rows[row_idx];
                let (rect, _) = ui
                    .allocate_exact_size(egui::vec2(avail_w, FS_ROW_HEIGHT), egui::Sense::hover());

                // Subtle proportional heat fill across the row background
                if row.pct_of_total > 0.005 {
                    let bar_col = if row.is_dir {
                        ACCENT
                    } else {
                        size_color(row.size_bytes)
                    };
                    let fill_rect = egui::Rect::from_min_max(
                        rect.min,
                        egui::pos2(rect.left() + rect.width() * row.pct_of_total, rect.bottom()),
                    );
                    ui.painter().rect_filled(
                        fill_rect,
                        CornerRadius::same(2),
                        Color32::from_rgba_unmultiplied(bar_col.r(), bar_col.g(), bar_col.b(), 20),
                    );
                }

                // Render row contents inside allocated rect
                let mut child_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                child_ui.spacing_mut().item_spacing.x = 4.0;

                // Right-aligned fixed width for size + percentage (122px)
                let right_reserve = 122.0;
                let left_max = (avail_w - right_reserve).max(80.0);

                // Left side: indent + chevron + truncated name
                let indent = (row.depth as f32 * 12.0).min(left_max * 0.45);
                if indent > 0.0 {
                    child_ui.add_space(indent);
                }

                if row.has_children {
                    let glyph = if row.is_expanded { "v" } else { ">" };
                    if child_ui
                        .add(
                            egui::Button::new(
                                RichText::new(glyph)
                                    .monospace()
                                    .size(10.5)
                                    .color(TEXT_MUTED),
                            )
                            .frame(false)
                            .min_size(egui::vec2(13.0, FS_ROW_HEIGHT - 2.0)),
                        )
                        .clicked()
                    {
                        toggle_id = Some(row.node_id);
                    }
                } else if app.file_view_mode == FileViewMode::Tree {
                    child_ui.add_space(15.0);
                }

                let name_color = if row.is_match {
                    WARNING
                } else if row.is_dir {
                    ACCENT
                } else {
                    TEXT_PRIMARY
                };

                let remaining_left = (rect.left() + left_max - child_ui.cursor().left()).max(40.0);
                let name_resp = child_ui
                    .allocate_ui_with_layout(
                        egui::vec2(remaining_left, FS_ROW_HEIGHT - 2.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&row.display_name)
                                        .monospace()
                                        .size(11.5)
                                        .color(name_color),
                                )
                                .truncate()
                                .sense(egui::Sense::click()),
                            )
                        },
                    )
                    .inner;

                if name_resp.double_clicked() {
                    reveal_rel = Some((row.rel_path.clone(), row.is_dir));
                } else if name_resp.clicked() && row.has_children {
                    toggle_id = Some(row.node_id);
                }

                if name_resp.hovered() {
                    name_resp.on_hover_ui(|ui| {
                        ui.label(
                            RichText::new(&row.rel_path)
                                .monospace()
                                .size(11.5)
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} ({} bytes)  ·  {}",
                                row.size_str, row.size_bytes, row.pct_str
                            ))
                            .monospace()
                            .size(11.0)
                            .color(WARNING),
                        );
                        if row.is_dir {
                            ui.label(
                                RichText::new(format!("{} files inside", row.file_count))
                                    .size(11.0)
                                    .color(TEXT_MUTED),
                            );
                        }
                        ui.label(
                            RichText::new("Double-click to open folder")
                                .size(10.5)
                                .color(TEXT_FAINT),
                        );
                    });
                }

                // Right side: tabular size + % share
                child_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("{:>5}", row.pct_str))
                            .monospace()
                            .size(10.5)
                            .color(TEXT_FAINT),
                    );
                    ui.label(
                        RichText::new(format!("{:>9}", row.size_str))
                            .monospace()
                            .size(11.5)
                            .color(size_color(row.size_bytes)),
                    );
                });
            }
        });

    if let Some(id) = toggle_id {
        app.toggle_fs_node_expand(id);
    }

    if let Some((rel, is_dir)) = reveal_rel {
        let target = artifact_root.join(&rel);
        let open_dir = if is_dir {
            target
        } else {
            target
                .parent()
                .map_or_else(|| artifact_root.to_path_buf(), Path::to_path_buf)
        };
        let _ = open::that(open_dir);
    }
}

fn render_virtualized_dep_tree(
    app: &mut WorkbenchApp,
    ui: &mut Ui,
    graph: Arc<devsweep_core::deps::DepGraph>,
) {
    // Source & count badge bar
    ui.horizontal_wrapped(|ui| {
        let src_col = if graph.source.is_lockfile() {
            SUCCESS
        } else {
            WARNING
        };
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(
                src_col.r(),
                src_col.g(),
                src_col.b(),
                26,
            ))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(egui::Margin::symmetric(6, 1))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(graph.source.label())
                        .monospace()
                        .size(11.0)
                        .color(src_col),
                );
            });

        ui.label(
            RichText::new(format!("Direct: {}", graph.direct_count))
                .monospace()
                .size(11.0)
                .color(TEXT_MUTED),
        );
        ui.label(
            RichText::new(format!("Transitive: {}", graph.transitive_count))
                .monospace()
                .size(11.0)
                .color(TEXT_MUTED),
        );
        ui.label(
            RichText::new(format!("Total: {}", graph.total_packages()))
                .monospace()
                .size(11.0)
                .color(TEXT_MUTED),
        );

        if !app.expanded_dep_rows.is_empty() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Collapse All").size(11.0).color(TEXT_MUTED),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    app.collapse_all_deps();
                }
            });
        }
    });

    if let Some(ref note) = graph.notes {
        ui.add_space(4.0);
        ui.label(RichText::new(note).size(11.5).color(TEXT_FAINT));
    }

    if graph.roots.is_empty() {
        return;
    }

    ui.add_space(6.0);
    let mut query_changed = false;
    ui.horizontal(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(&mut app.dep_search_query)
                .desired_width((ui.available_width() - 48.0).max(120.0))
                .hint_text("Search package / reverse lookup..."),
        );
        if edit.changed() {
            query_changed = true;
        }
        if !app.dep_search_query.is_empty()
            && ui
                .add(egui::Button::new(RichText::new("Clear").size(11.0)).frame(false))
                .clicked()
        {
            app.dep_search_query.clear();
            query_changed = true;
        }
    });
    if query_changed {
        app.rebuild_dep_flat_rows();
    }
    ui.add_space(6.0);

    if app.flat_dep_rows.is_empty() {
        ui.label(
            RichText::new("No packages match that query.")
                .size(12.0)
                .color(TEXT_FAINT),
        );
        return;
    }

    if app.dep_truncated {
        ui.label(
            RichText::new("Showing first 8,000 rows — use search to narrow down.")
                .size(11.0)
                .color(WARNING),
        );
        ui.add_space(4.0);
    }

    let mut toggle_key: Option<u64> = None;
    let total_rows = app.flat_dep_rows.len();

    egui::ScrollArea::both()
        .id_salt("dep_tree_virtual_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, DEP_ROW_HEIGHT, total_rows, |ui, row_range| {
            for row_idx in row_range {
                let row = &app.flat_dep_rows[row_idx];
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if row.depth > 0 {
                        ui.add_space(row.depth as f32 * 14.0);
                    }

                    if row.has_children {
                        let glyph = if row.is_expanded { "v" } else { ">" };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(glyph)
                                        .monospace()
                                        .size(11.0)
                                        .color(TEXT_MUTED),
                                )
                                .frame(false)
                                .min_size(egui::vec2(14.0, DEP_ROW_HEIGHT - 2.0)),
                            )
                            .clicked()
                        {
                            toggle_key = Some(row.row_key);
                        }
                    } else {
                        ui.add_space(16.0);
                    }

                    let color = if row.is_match || row.is_cycle {
                        WARNING
                    } else if row.is_workspace_member {
                        ACCENT
                    } else if row.is_deduped {
                        TEXT_FAINT
                    } else if row.is_direct {
                        TEXT_PRIMARY
                    } else {
                        TEXT_MUTED
                    };

                    let resp = ui.add(
                        egui::Label::new(
                            RichText::new(&row.label)
                                .monospace()
                                .size(11.5)
                                .color(color),
                        )
                        .sense(egui::Sense::click()),
                    );

                    if resp.clicked() && row.has_children {
                        toggle_key = Some(row.row_key);
                    }

                    if resp.hovered() {
                        resp.on_hover_ui(|ui| {
                            let parents = graph.parent_labels(row.node_id);
                            if row.is_deduped {
                                ui.label(
                                    RichText::new("(*) Already expanded above in this tree")
                                        .size(11.0)
                                        .color(WARNING),
                                );
                            }
                            if parents.is_empty() {
                                ui.label(
                                    RichText::new("Top-level root / direct dependency")
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                ui.label(RichText::new("Pulled in by:").strong().size(11.5));
                                for p in parents.iter().take(12) {
                                    ui.label(
                                        RichText::new(p).monospace().size(11.0).color(TEXT_PRIMARY),
                                    );
                                }
                                if parents.len() > 12 {
                                    ui.label(
                                        RichText::new(format!("... +{} more", parents.len() - 12))
                                            .size(11.0)
                                            .color(TEXT_FAINT),
                                    );
                                }
                            }
                        });
                    }
                });
            }
        });

    if let Some(key) = toggle_key {
        app.toggle_dep_row_expand(key);
    }
}
