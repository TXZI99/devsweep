use crate::state::{DepLoadState, WorkbenchApp};
use crate::theme::{
    ecosystem_color, size_color, ACCENT, BG_SURFACE, BORDER_SUBTLE, SUCCESS, TEXT_FAINT,
    TEXT_MUTED, TEXT_PRIMARY, WARNING,
};
use devsweep_core::deps::{DepGraph, NodeId};
use devsweep_core::rules::{format_age, format_size, rebuild_hint, ArtifactKind};
use egui::{Color32, CornerRadius, RichText, Stroke, Ui};
use std::collections::HashSet;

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

    let Some(artifact) = app.inspected_artifact().cloned() else {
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
                    "Click any row in the table to inspect disk details and its transitive lockfile dependency tree.",
                )
                .size(12.0)
                .color(TEXT_FAINT),
            );
        });
        return;
    };

    // Overview Card
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let eco_col = ecosystem_color(artifact.ecosystem);
                ui.label(
                    RichText::new(&artifact.project_name)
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
                                RichText::new(artifact.ecosystem.label())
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
                    kv_row(
                        ui,
                        "Size",
                        &format_size(artifact.size_bytes),
                        size_color(artifact.size_bytes),
                    );
                    kv_row(
                        ui,
                        "Files",
                        &format!("{}", artifact.file_count),
                        TEXT_PRIMARY,
                    );
                    kv_row(
                        ui,
                        "Last Touched",
                        &format_age(artifact.last_modified),
                        if artifact.age_days >= 30 {
                            SUCCESS
                        } else {
                            TEXT_PRIMARY
                        },
                    );
                    kv_row(
                        ui,
                        "Kind",
                        match artifact.kind {
                            ArtifactKind::ProjectArtifact => "Project Artifact",
                            ArtifactKind::GlobalCache => "Global Dev Cache",
                        },
                        ACCENT,
                    );
                });

            ui.add_space(6.0);
            ui.label(
                RichText::new(artifact.path.display().to_string())
                    .monospace()
                    .size(11.0)
                    .color(TEXT_MUTED),
            );

            ui.add_space(6.0);
            ui.label(
                RichText::new(rebuild_hint(
                    artifact.ecosystem,
                    &artifact.artifact_name,
                    artifact.kind,
                ))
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
                    let _ = open::that(&artifact.path);
                }
                if artifact.kind == ArtifactKind::ProjectArtifact
                    && ui
                        .add(
                            egui::Button::new(RichText::new("Open Project").size(11.5))
                                .fill(Color32::from_rgb(34, 40, 52))
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
                        )
                        .clicked()
                {
                    let _ = open::that(&artifact.project_root);
                }
            });
        });

    ui.add_space(10.0);
    ui.separator();
    ui.add_space(8.0);

    // Dependency Tree Section
    ui.label(
        RichText::new("DEPENDENCY TREE")
            .size(11.0)
            .strong()
            .monospace()
            .color(TEXT_MUTED),
    );
    ui.add_space(6.0);

    if artifact.kind == ArtifactKind::GlobalCache {
        ui.label(
            RichText::new(
                "Global developer caches are shared package stores across all local projects and do not belong to a single lockfile.",
            )
            .size(12.0)
            .color(TEXT_MUTED),
        );
        return;
    }

    let key = (artifact.project_root.clone(), artifact.ecosystem);
    let dep_state = app.dep_cache.get(&key).cloned();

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
            render_dep_graph(app, ui, &graph);
        }
    }
}

fn kv_row(ui: &mut Ui, key: &str, val: &str, val_color: Color32) {
    ui.label(RichText::new(key).size(11.5).color(TEXT_MUTED));
    ui.label(RichText::new(val).monospace().size(12.0).color(val_color));
    ui.end_row();
}

fn render_dep_graph(app: &mut WorkbenchApp, ui: &mut Ui, graph: &DepGraph) {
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
            RichText::new(format!(
                "Direct: {}  |  Transitive: {}  |  Total: {}",
                graph.direct_count,
                graph.transitive_count,
                graph.total_packages()
            ))
            .monospace()
            .size(11.0)
            .color(TEXT_MUTED),
        );
    });

    if let Some(ref note) = graph.notes {
        ui.add_space(4.0);
        ui.label(RichText::new(note).size(11.5).color(TEXT_FAINT));
    }

    if graph.roots.is_empty() {
        return;
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.dep_search_query)
                .desired_width(ui.available_width() - 48.0)
                .hint_text("Search package / reverse lookup..."),
        );
        if !app.dep_search_query.is_empty()
            && ui
                .add(egui::Button::new(RichText::new("Clear").size(11.0)).frame(false))
                .clicked()
        {
            app.dep_search_query.clear();
        }
    });
    ui.add_space(6.0);

    let filtering = !app.dep_search_query.trim().is_empty();
    let (exact_matches, visible_nodes) = if filtering {
        graph.matching_subgraph(&app.dep_search_query)
    } else {
        (HashSet::new(), HashSet::new())
    };

    if filtering && exact_matches.is_empty() {
        ui.label(
            RichText::new("No packages match that query.")
                .size(12.0)
                .color(TEXT_FAINT),
        );
        return;
    }

    egui::ScrollArea::vertical()
        .id_salt("dep_tree_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut path_stack = HashSet::new();
            for &root_id in &graph.roots {
                if filtering && !visible_nodes.contains(&root_id) {
                    continue;
                }
                render_dep_node(
                    ui,
                    graph,
                    root_id,
                    0,
                    filtering,
                    &exact_matches,
                    &visible_nodes,
                    &mut path_stack,
                    "root",
                );
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_dep_node(
    ui: &mut Ui,
    graph: &DepGraph,
    node_id: NodeId,
    depth: usize,
    filtering: bool,
    exact_matches: &HashSet<NodeId>,
    visible_nodes: &HashSet<NodeId>,
    path_stack: &mut HashSet<NodeId>,
    parent_salt: &str,
) {
    let Some(node) = graph.node(node_id) else {
        return;
    };

    // Guard against cyclic dependency graphs & pathological depth.
    if depth > 24 || !path_stack.insert(node_id) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{}@{} (cycle)", node.name, node.version))
                    .monospace()
                    .size(11.5)
                    .color(WARNING),
            );
        });
        return;
    }

    let is_match = exact_matches.contains(&node_id);
    let visible_children: Vec<NodeId> = node
        .children
        .iter()
        .copied()
        .filter(|cid| !filtering || visible_nodes.contains(cid))
        .collect();

    let mut label_text = node.name.clone();
    if !node.version.is_empty() {
        label_text.push('@');
        label_text.push_str(&node.version);
    }
    if node.is_workspace_member {
        label_text.push_str("  [workspace]");
    } else if node.is_dev {
        label_text.push_str("  [dev]");
    }
    if !node.children.is_empty() {
        label_text.push_str(&format!("  ({})", node.children.len()));
    }

    let text_color = if is_match {
        WARNING
    } else if node.is_workspace_member {
        ACCENT
    } else if node.is_direct {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };

    let rich = RichText::new(label_text)
        .monospace()
        .size(11.5)
        .color(text_color);

    let salt = format!("{parent_salt}/{}_{}", node_id.0, depth);
    let parents = graph.parent_labels(node_id);

    if visible_children.is_empty() {
        let resp = ui.label(rich);
        if !parents.is_empty() {
            resp.on_hover_text(format!("Pulled in by:\n{}", parents.join("\n")));
        }
    } else {
        let default_open =
            node.is_workspace_member || (filtering && visible_nodes.contains(&node_id));
        let header = egui::CollapsingHeader::new(rich)
            .id_salt(&salt)
            .default_open(default_open);

        let state = if filtering {
            header.open(Some(true))
        } else {
            header
        };

        let header_resp = state.show(ui, |ui| {
            for child_id in visible_children {
                render_dep_node(
                    ui,
                    graph,
                    child_id,
                    depth + 1,
                    filtering,
                    exact_matches,
                    visible_nodes,
                    path_stack,
                    &salt,
                );
            }
        });

        if !parents.is_empty() {
            header_resp
                .header_response
                .on_hover_text(format!("Pulled in by:\n{}", parents.join("\n")));
        }
    }

    path_stack.remove(&node_id);
}
