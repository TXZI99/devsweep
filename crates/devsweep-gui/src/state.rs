use crate::ui;
use devsweep_core::cleaner::{clean_batch_streaming, CleanEvent, DeleteMode};
use devsweep_core::config::{AppConfig, ScanRootConfig};
use devsweep_core::deps::{analyze_project_dependencies, DepGraph, NodeId};
use devsweep_core::fs_tree::{inspect_dir_tree, DirTree, FsNodeId};
use devsweep_core::rules::{clean_path_display, format_age, format_size, ArtifactKind, Ecosystem};
use devsweep_core::scanner::{scan_multi, Artifact, ScanEvent, ScanOptions};
use egui::Context;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const MAX_FLAT_DEP_ROWS: usize = 8_000;
const MAX_DEP_DEPTH: usize = 32;
const MAX_FLAT_FS_ROWS: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Size,
    Age,
    Ecosystem,
    Name,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Files,
    Dependencies,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileViewMode {
    Tree,
    LargestFiles,
}

#[derive(Debug, Clone)]
pub enum DepLoadState {
    Loading,
    Ready(Arc<DepGraph>),
}

#[derive(Debug, Clone)]
pub enum FsLoadState {
    Loading,
    Ready(Arc<DirTree>),
}

/// Preformatted row display strings computed once per artifact (zero per-frame formatting).
#[derive(Debug, Clone)]
pub struct ArtifactRowCache {
    pub size_str: String,
    pub age_str: String,
    pub path_str: String,
    pub lower_haystack: String,
}

impl ArtifactRowCache {
    pub fn from_artifact(a: &Artifact) -> Self {
        let path_str = clean_path_display(&a.path);
        let lower_haystack = format!(
            "{} {} {} {}",
            path_str.to_ascii_lowercase(),
            a.project_name.to_ascii_lowercase(),
            a.ecosystem.label().to_ascii_lowercase(),
            a.artifact_name.to_ascii_lowercase()
        );
        Self {
            size_str: format_size(a.size_bytes),
            age_str: format_age(a.last_modified),
            path_str,
            lower_haystack,
        }
    }
}

/// A single precomputed visible row for the virtualized dependency tree (`show_rows`).
#[derive(Debug, Clone)]
pub struct FlatDepRow {
    pub row_key: u64,
    pub node_id: NodeId,
    pub depth: usize,
    pub label: String,
    pub has_children: bool,
    pub is_expanded: bool,
    pub is_match: bool,
    pub is_workspace_member: bool,
    pub is_direct: bool,
    pub is_cycle: bool,
    pub is_deduped: bool,
}

/// A single precomputed visible row for the virtualized file/folder breakdown (`show_rows`).
#[derive(Debug, Clone)]
pub struct FlatFsRow {
    pub node_id: FsNodeId,
    pub depth: usize,
    pub is_dir: bool,
    pub has_children: bool,
    pub is_expanded: bool,
    pub is_match: bool,
    pub display_name: String,
    pub rel_path: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub size_str: String,
    pub pct_of_total: f32,
    pub pct_str: String,
}

pub struct ScanWorker {
    pub rx: Receiver<ScanEvent>,
    pub cancel: Arc<AtomicBool>,
    pub dirs_scanned: usize,
    pub artifacts_found: usize,
    pub total_bytes: u64,
}

pub struct CleanWorker {
    pub rx: Receiver<CleanEvent>,
    pub cancel: Arc<AtomicBool>,
    pub mode: DeleteMode,
    pub completed: usize,
    pub total: usize,
    pub freed_bytes: u64,
    pub current_path: PathBuf,
}

pub type DepCacheKey = (PathBuf, Ecosystem);
pub type DepResultMsg = (DepCacheKey, Arc<DepGraph>);
pub type FsResultMsg = (PathBuf, Arc<DirTree>);

pub struct StatusBanner {
    pub message: String,
    pub is_error: bool,
}

pub struct WorkbenchApp {
    pub config: AppConfig,

    // Discovered items & preformatted row cache
    pub artifacts: Vec<Artifact>,
    pub row_caches: Vec<ArtifactRowCache>,
    pub filtered_indices: Vec<usize>,
    pub selected_paths: HashSet<PathBuf>,
    pub inspected_path: Option<PathBuf>,

    // Cached aggregates (zero per-frame HashMap/sum/sort allocations)
    pub cached_reclaimable: u64,
    pub cached_max_size: u64,
    pub cached_breakdown: Vec<(Ecosystem, u64)>,
    pub cached_selected_count: usize,
    pub cached_selected_bytes: u64,

    // Filters & sorting
    pub search_query: String,
    pub enabled_ecosystems: HashSet<Ecosystem>,
    pub sort_col: SortColumn,
    pub sort_desc: bool,

    // Background workers
    pub scan_worker: Option<ScanWorker>,
    pub clean_worker: Option<CleanWorker>,
    pub dep_cache: HashMap<DepCacheKey, DepLoadState>,
    pub dep_rx: Option<Receiver<DepResultMsg>>,
    pub dep_tx: mpsc::Sender<DepResultMsg>,
    pub fs_cache: HashMap<PathBuf, FsLoadState>,
    pub fs_rx: Option<Receiver<FsResultMsg>>,
    pub fs_tx: mpsc::Sender<FsResultMsg>,
    pub active_fs_cancel: Option<Arc<AtomicBool>>,

    // Inspector UI state
    pub inspector_open: bool,
    pub inspector_tab: InspectorTab,
    pub file_view_mode: FileViewMode,
    pub file_search_query: String,
    pub expanded_fs_nodes: HashSet<FsNodeId>,
    pub flat_fs_rows: Vec<FlatFsRow>,
    pub fs_truncated: bool,

    // Virtualized dependency tree state
    pub dep_search_query: String,
    pub expanded_dep_rows: HashSet<u64>,
    pub flat_dep_rows: Vec<FlatDepRow>,
    pub dep_truncated: bool,

    // Modals & telemetry
    pub show_confirm_modal: bool,
    pub last_scan_elapsed: Option<Duration>,
    pub last_scan_dirs: usize,
    pub total_freed_bytes: u64,
    pub status_banner: Option<StatusBanner>,
}

impl WorkbenchApp {
    pub fn new() -> Self {
        let config = AppConfig::load();
        let (dep_tx, dep_rx) = mpsc::channel();
        let (fs_tx, fs_rx) = mpsc::channel();
        let enabled_ecosystems: HashSet<Ecosystem> = Ecosystem::ALL.iter().copied().collect();

        Self {
            config,
            artifacts: Vec::new(),
            row_caches: Vec::new(),
            filtered_indices: Vec::new(),
            selected_paths: HashSet::new(),
            inspected_path: None,
            cached_reclaimable: 0,
            cached_max_size: 1,
            cached_breakdown: Vec::new(),
            cached_selected_count: 0,
            cached_selected_bytes: 0,
            search_query: String::new(),
            enabled_ecosystems,
            sort_col: SortColumn::Size,
            sort_desc: true,
            scan_worker: None,
            clean_worker: None,
            dep_cache: HashMap::new(),
            dep_rx: Some(dep_rx),
            dep_tx,
            fs_cache: HashMap::new(),
            fs_rx: Some(fs_rx),
            fs_tx,
            active_fs_cancel: None,
            inspector_open: true,
            inspector_tab: InspectorTab::Files,
            file_view_mode: FileViewMode::Tree,
            file_search_query: String::new(),
            expanded_fs_nodes: HashSet::new(),
            flat_fs_rows: Vec::new(),
            fs_truncated: false,
            dep_search_query: String::new(),
            expanded_dep_rows: HashSet::new(),
            flat_dep_rows: Vec::new(),
            dep_truncated: false,
            show_confirm_modal: false,
            last_scan_elapsed: None,
            last_scan_dirs: 0,
            total_freed_bytes: 0,
            status_banner: None,
        }
    }

    pub fn save_config(&self) {
        let _ = self.config.save();
    }

    pub fn add_scan_root(&mut self, path: PathBuf) {
        let canon = path.canonicalize().unwrap_or(path);
        if !self.config.scan_roots.iter().any(|r| r.path == canon) {
            self.config.scan_roots.push(ScanRootConfig {
                path: canon,
                enabled: true,
            });
            self.save_config();
        }
    }

    pub fn remove_scan_root(&mut self, index: usize) {
        if index < self.config.scan_roots.len() {
            self.config.scan_roots.remove(index);
            self.save_config();
        }
    }

    pub fn start_scan(&mut self, ctx: &Context) {
        if self.scan_worker.is_some() || self.clean_worker.is_some() {
            return;
        }

        let roots: Vec<PathBuf> = self
            .config
            .scan_roots
            .iter()
            .filter(|r| r.enabled)
            .map(|r| r.path.clone())
            .collect();

        if roots.is_empty() && !self.config.include_global_caches {
            self.status_banner = Some(StatusBanner {
                message: "Add at least one scan folder or enable Global Dev Caches first.".into(),
                is_error: true,
            });
            return;
        }

        if let Some(ref c) = self.active_fs_cancel {
            c.store(true, Ordering::Relaxed);
        }
        self.active_fs_cancel = None;

        self.artifacts.clear();
        self.row_caches.clear();
        self.filtered_indices.clear();
        self.selected_paths.clear();
        self.inspected_path = None;
        self.dep_cache.clear();
        self.fs_cache.clear();
        self.flat_dep_rows.clear();
        self.expanded_dep_rows.clear();
        self.flat_fs_rows.clear();
        self.expanded_fs_nodes.clear();
        self.status_banner = None;
        self.last_scan_elapsed = None;
        self.recompute_cached_stats();

        let options = ScanOptions {
            min_size_bytes: 0,
            older_than_days: None,
            ecosystems: None,
            max_depth: None,
            include_global_caches: self.config.include_global_caches,
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_clone = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let (inner_tx, inner_rx) = mpsc::channel();
            let forward_ctx = ctx_clone.clone();
            let forward_handle = thread::spawn(move || {
                while let Ok(evt) = inner_rx.recv() {
                    let is_finished = matches!(evt, ScanEvent::Finished { .. });
                    let _ = tx.send(evt);
                    forward_ctx.request_repaint();
                    if is_finished {
                        break;
                    }
                }
            });

            let _ = scan_multi(&roots, &options, None, cancel_clone, Some(inner_tx));
            let _ = forward_handle.join();
            ctx_clone.request_repaint();
        });

        self.scan_worker = Some(ScanWorker {
            rx,
            cancel,
            dirs_scanned: 0,
            artifacts_found: 0,
            total_bytes: 0,
        });
    }

    pub fn cancel_scan(&mut self) {
        if let Some(ref worker) = self.scan_worker {
            worker.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn inspect_artifact(&mut self, art_idx: usize, ctx: &Context) {
        let Some(artifact) = self.artifacts.get(art_idx).cloned() else {
            return;
        };
        let already_same = self.inspected_path.as_ref() == Some(&artifact.path);
        self.inspected_path = Some(artifact.path.clone());
        self.inspector_open = true;

        if artifact.kind == ArtifactKind::GlobalCache {
            self.inspector_tab = InspectorTab::Files;
        }

        if already_same {
            return;
        }

        // Cancel any previous in-flight directory tree scan so rapid row clicking stays instant.
        if let Some(ref prev_cancel) = self.active_fs_cancel {
            prev_cancel.store(true, Ordering::Relaxed);
        }
        self.active_fs_cancel = None;

        self.dep_search_query.clear();
        self.expanded_dep_rows.clear();
        self.flat_dep_rows.clear();
        self.dep_truncated = false;

        self.file_search_query.clear();
        self.expanded_fs_nodes.clear();
        self.flat_fs_rows.clear();
        self.fs_truncated = false;

        // 1. Trigger lazy async File & Subfolder Size Tree inspection (for ALL artifacts & caches).
        let fs_key = artifact.path.clone();
        match self.fs_cache.get(&fs_key) {
            Some(FsLoadState::Ready(_)) => {
                self.rebuild_fs_flat_rows();
            }
            Some(FsLoadState::Loading) => {}
            None => {
                self.fs_cache.insert(fs_key.clone(), FsLoadState::Loading);
                let tx = self.fs_tx.clone();
                let ctx_clone = ctx.clone();
                let cancel = Arc::new(AtomicBool::new(false));
                let cancel_clone = Arc::clone(&cancel);
                self.active_fs_cancel = Some(cancel);

                thread::spawn(move || {
                    let tree = inspect_dir_tree(&fs_key, &cancel_clone);
                    let _ = tx.send((fs_key, Arc::new(tree)));
                    ctx_clone.request_repaint();
                });
            }
        }

        // 2. Trigger lazy async Lockfile Dependency Graph (for project artifacts).
        if artifact.kind == ArtifactKind::ProjectArtifact {
            let dep_key = (artifact.project_root.clone(), artifact.ecosystem);
            match self.dep_cache.get(&dep_key) {
                Some(DepLoadState::Ready(_)) => {
                    self.rebuild_dep_flat_rows();
                }
                Some(DepLoadState::Loading) => {}
                None => {
                    self.dep_cache
                        .insert(dep_key.clone(), DepLoadState::Loading);
                    let tx = self.dep_tx.clone();
                    let ctx_clone = ctx.clone();

                    thread::spawn(move || {
                        let graph = analyze_project_dependencies(&dep_key.0, dep_key.1);
                        let _ = tx.send((dep_key, Arc::new(graph)));
                        ctx_clone.request_repaint();
                    });
                }
            }
        }
    }

    pub fn toggle_fs_node_expand(&mut self, node_id: FsNodeId) {
        if !self.expanded_fs_nodes.remove(&node_id) {
            self.expanded_fs_nodes.insert(node_id);
        }
        self.rebuild_fs_flat_rows();
    }

    pub fn collapse_all_fs(&mut self) {
        self.expanded_fs_nodes.clear();
        self.rebuild_fs_flat_rows();
    }

    /// Rebuilds the cached flat list of visible file/folder rows for O(visible_rows) rendering.
    pub fn rebuild_fs_flat_rows(&mut self) {
        self.flat_fs_rows.clear();
        self.fs_truncated = false;

        let Some(path) = self.inspected_path.clone() else {
            return;
        };
        let Some(FsLoadState::Ready(tree)) = self.fs_cache.get(&path) else {
            return;
        };
        let tree = Arc::clone(tree);
        let total_bytes = tree.total_bytes.max(1);
        let q = self.file_search_query.trim().to_ascii_lowercase();
        let filtering = !q.is_empty();

        match self.file_view_mode {
            FileViewMode::LargestFiles => {
                for &id in &tree.largest_files {
                    let Some(entry) = tree.node(id) else {
                        continue;
                    };
                    if filtering
                        && !entry.name.to_ascii_lowercase().contains(&q)
                        && !entry.rel_path.to_ascii_lowercase().contains(&q)
                    {
                        continue;
                    }
                    let pct = (entry.size_bytes as f32 / total_bytes as f32).clamp(0.0, 1.0);
                    self.flat_fs_rows.push(FlatFsRow {
                        node_id: id,
                        depth: 0,
                        is_dir: false,
                        has_children: false,
                        is_expanded: false,
                        is_match: filtering,
                        display_name: entry.rel_path.clone(),
                        rel_path: entry.rel_path.clone(),
                        size_bytes: entry.size_bytes,
                        file_count: 1,
                        size_str: format_size(entry.size_bytes),
                        pct_of_total: pct,
                        pct_str: format_pct(pct),
                    });
                }
            }
            FileViewMode::Tree => {
                let (exact_matches, visible_nodes) = if filtering {
                    tree.matching_nodes(&q)
                } else {
                    (HashSet::new(), HashSet::new())
                };
                if filtering && exact_matches.is_empty() {
                    return;
                }

                for &root_id in &tree.roots {
                    if filtering && !visible_nodes.contains(&root_id) {
                        continue;
                    }
                    self.flatten_fs_node(
                        &tree,
                        root_id,
                        0,
                        total_bytes,
                        filtering,
                        &exact_matches,
                        &visible_nodes,
                    );
                    if self.fs_truncated {
                        break;
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn flatten_fs_node(
        &mut self,
        tree: &DirTree,
        node_id: FsNodeId,
        depth: usize,
        total_bytes: u64,
        filtering: bool,
        exact_matches: &HashSet<FsNodeId>,
        visible_nodes: &HashSet<FsNodeId>,
    ) {
        if self.flat_fs_rows.len() >= MAX_FLAT_FS_ROWS {
            self.fs_truncated = true;
            return;
        }
        let Some(entry) = tree.node(node_id) else {
            return;
        };

        let visible_children: Vec<FsNodeId> = entry
            .children
            .iter()
            .copied()
            .filter(|cid| !filtering || visible_nodes.contains(cid))
            .collect();
        let has_children = entry.is_dir && !visible_children.is_empty();
        let is_expanded = has_children
            && (if filtering {
                visible_children
                    .iter()
                    .any(|cid| visible_nodes.contains(cid))
            } else {
                self.expanded_fs_nodes.contains(&node_id)
            });

        let pct = (entry.size_bytes as f32 / total_bytes as f32).clamp(0.0, 1.0);
        let display_name = if entry.is_dir {
            format!("{}/", entry.name)
        } else {
            entry.name.clone()
        };

        self.flat_fs_rows.push(FlatFsRow {
            node_id,
            depth,
            is_dir: entry.is_dir,
            has_children,
            is_expanded,
            is_match: exact_matches.contains(&node_id),
            display_name,
            rel_path: entry.rel_path.clone(),
            size_bytes: entry.size_bytes,
            file_count: entry.file_count,
            size_str: format_size(entry.size_bytes),
            pct_of_total: pct,
            pct_str: format_pct(pct),
        });

        if is_expanded {
            for child_id in visible_children {
                self.flatten_fs_node(
                    tree,
                    child_id,
                    depth + 1,
                    total_bytes,
                    filtering,
                    exact_matches,
                    visible_nodes,
                );
                if self.fs_truncated {
                    break;
                }
            }
        }
    }

    pub fn toggle_dep_row_expand(&mut self, row_key: u64) {
        if !self.expanded_dep_rows.remove(&row_key) {
            self.expanded_dep_rows.insert(row_key);
        }
        self.rebuild_dep_flat_rows();
    }

    pub fn collapse_all_deps(&mut self) {
        self.expanded_dep_rows.clear();
        self.rebuild_dep_flat_rows();
    }

    /// Flattens the current inspected project's dependency DAG into a bounded,
    /// diamond-deduplicated `Vec<FlatDepRow>` for O(visible_rows) virtualized rendering.
    pub fn rebuild_dep_flat_rows(&mut self) {
        self.flat_dep_rows.clear();
        self.dep_truncated = false;

        let Some(artifact) = self.inspected_artifact() else {
            return;
        };
        if artifact.kind != ArtifactKind::ProjectArtifact {
            return;
        }
        let key = (artifact.project_root.clone(), artifact.ecosystem);
        let Some(DepLoadState::Ready(graph)) = self.dep_cache.get(&key) else {
            return;
        };
        let graph = Arc::clone(graph);

        let filtering = !self.dep_search_query.trim().is_empty();
        let (exact_matches, visible_nodes) = if filtering {
            graph.matching_subgraph(&self.dep_search_query)
        } else {
            (HashSet::new(), HashSet::new())
        };

        if filtering && exact_matches.is_empty() {
            return;
        }

        let mut expanded_dag_nodes: HashSet<NodeId> = HashSet::new();
        let mut path_stack: HashSet<NodeId> = HashSet::new();

        for &root_id in &graph.roots {
            if filtering && !visible_nodes.contains(&root_id) {
                continue;
            }
            let root_key = fnv_step(0xcbf2_9ce4_8422_2325, root_id.0 as u64);
            let is_ws_root = graph.node(root_id).is_some_and(|n| n.is_workspace_member);
            if is_ws_root
                && !filtering
                && self.expanded_dep_rows.is_empty()
                && Some(&root_id) == graph.roots.first()
            {
                self.expanded_dep_rows.insert(root_key);
            }

            self.flatten_dep_node(
                &graph,
                root_id,
                root_key,
                0,
                filtering,
                &exact_matches,
                &visible_nodes,
                &mut path_stack,
                &mut expanded_dag_nodes,
            );
            if self.dep_truncated {
                break;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn flatten_dep_node(
        &mut self,
        graph: &DepGraph,
        node_id: NodeId,
        row_key: u64,
        depth: usize,
        filtering: bool,
        exact_matches: &HashSet<NodeId>,
        visible_nodes: &HashSet<NodeId>,
        path_stack: &mut HashSet<NodeId>,
        expanded_dag_nodes: &mut HashSet<NodeId>,
    ) {
        if self.flat_dep_rows.len() >= MAX_FLAT_DEP_ROWS {
            self.dep_truncated = true;
            return;
        }

        let Some(node) = graph.node(node_id) else {
            return;
        };

        let is_cycle = depth > MAX_DEP_DEPTH || !path_stack.insert(node_id);
        let is_match = exact_matches.contains(&node_id);

        if is_cycle {
            self.flat_dep_rows.push(FlatDepRow {
                row_key,
                node_id,
                depth,
                label: format_node_label(node, true, false),
                has_children: false,
                is_expanded: false,
                is_match,
                is_workspace_member: node.is_workspace_member,
                is_direct: node.is_direct,
                is_cycle: true,
                is_deduped: false,
            });
            return;
        }

        let visible_children: Vec<NodeId> = node
            .children
            .iter()
            .copied()
            .filter(|cid| !filtering || visible_nodes.contains(cid))
            .collect();
        let has_children = !visible_children.is_empty();

        let wants_expand = has_children
            && (if filtering {
                visible_children
                    .iter()
                    .any(|cid| visible_nodes.contains(cid))
            } else {
                self.expanded_dep_rows.contains(&row_key)
            });

        let is_deduped = wants_expand && !expanded_dag_nodes.insert(node_id);
        let is_expanded = wants_expand && !is_deduped;

        self.flat_dep_rows.push(FlatDepRow {
            row_key,
            node_id,
            depth,
            label: format_node_label(node, false, is_deduped),
            has_children: has_children && !is_deduped,
            is_expanded,
            is_match,
            is_workspace_member: node.is_workspace_member,
            is_direct: node.is_direct,
            is_cycle: false,
            is_deduped,
        });

        if is_expanded {
            for child_id in visible_children {
                let child_key = fnv_step(row_key, child_id.0 as u64);
                self.flatten_dep_node(
                    graph,
                    child_id,
                    child_key,
                    depth + 1,
                    filtering,
                    exact_matches,
                    visible_nodes,
                    path_stack,
                    expanded_dag_nodes,
                );
                if self.dep_truncated {
                    break;
                }
            }
        }

        path_stack.remove(&node_id);
    }

    pub fn start_clean(&mut self, ctx: &Context) {
        if self.clean_worker.is_some() || self.scan_worker.is_some() {
            return;
        }

        let targets: Vec<Artifact> = self
            .artifacts
            .iter()
            .filter(|a| self.selected_paths.contains(&a.path))
            .cloned()
            .collect();

        if targets.is_empty() {
            self.show_confirm_modal = false;
            return;
        }

        let total = targets.len();
        let mode = self.config.default_delete_mode;
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_clone = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();
        let ctx_clone = ctx.clone();

        self.show_confirm_modal = false;

        thread::spawn(move || {
            let (inner_tx, inner_rx) = mpsc::channel();
            let forward_ctx = ctx_clone.clone();
            let forward_handle = thread::spawn(move || {
                while let Ok(evt) = inner_rx.recv() {
                    let done = matches!(evt, CleanEvent::Finished { .. });
                    let _ = tx.send(evt);
                    forward_ctx.request_repaint();
                    if done {
                        break;
                    }
                }
            });

            clean_batch_streaming(&targets, mode, &cancel_clone, &inner_tx);
            let _ = forward_handle.join();
            ctx_clone.request_repaint();
        });

        self.clean_worker = Some(CleanWorker {
            rx,
            cancel,
            mode,
            completed: 0,
            total,
            freed_bytes: 0,
            current_path: PathBuf::new(),
        });
    }

    pub fn cancel_clean(&mut self) {
        if let Some(ref worker) = self.clean_worker {
            worker.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn poll_workers(&mut self) {
        // Poll streaming scan worker
        let mut scan_done = None;
        let mut added_any = false;
        if let Some(ref mut worker) = self.scan_worker {
            while let Ok(event) = worker.rx.try_recv() {
                match event {
                    ScanEvent::Progress {
                        dirs_scanned,
                        artifacts_found,
                        total_bytes,
                    } => {
                        worker.dirs_scanned = dirs_scanned;
                        worker.artifacts_found = artifacts_found;
                        worker.total_bytes = total_bytes;
                    }
                    ScanEvent::ArtifactFound(artifact) => {
                        self.row_caches
                            .push(ArtifactRowCache::from_artifact(&artifact));
                        self.artifacts.push(artifact);
                        added_any = true;
                    }
                    ScanEvent::Finished {
                        dirs_scanned,
                        elapsed,
                        cancelled,
                    } => {
                        scan_done = Some((dirs_scanned, elapsed, cancelled));
                    }
                }
            }
        }

        if let Some((dirs_scanned, elapsed, cancelled)) = scan_done {
            self.scan_worker = None;
            self.last_scan_dirs = dirs_scanned;
            self.last_scan_elapsed = Some(elapsed);
            if cancelled {
                self.status_banner = Some(StatusBanner {
                    message: format!(
                        "Scan cancelled after {:.2}s ({} items discovered so far).",
                        elapsed.as_secs_f64(),
                        self.artifacts.len()
                    ),
                    is_error: false,
                });
            }
            added_any = true;
        }

        if added_any {
            self.rebuild_view();
        }

        // Poll async dependency graph results
        let mut dep_updated = false;
        if let Some(ref rx) = self.dep_rx {
            while let Ok((key, graph)) = rx.try_recv() {
                self.dep_cache.insert(key, DepLoadState::Ready(graph));
                dep_updated = true;
            }
        }
        if dep_updated {
            self.rebuild_dep_flat_rows();
        }

        // Poll async file/subfolder size tree results
        let mut fs_updated = false;
        if let Some(ref rx) = self.fs_rx {
            while let Ok((path, tree)) = rx.try_recv() {
                if tree.cancelled {
                    // Remove partial cancelled entry so clicking it again runs a full scan.
                    self.fs_cache.remove(&path);
                } else {
                    self.fs_cache.insert(path, FsLoadState::Ready(tree));
                    fs_updated = true;
                }
            }
        }
        if fs_updated {
            self.rebuild_fs_flat_rows();
        }

        // Poll batch clean worker
        let mut clean_done = None;
        if let Some(ref mut worker) = self.clean_worker {
            while let Ok(event) = worker.rx.try_recv() {
                match event {
                    CleanEvent::Progress {
                        completed,
                        total,
                        freed_bytes,
                        current_path,
                    } => {
                        worker.completed = completed;
                        worker.total = total;
                        worker.freed_bytes = freed_bytes;
                        worker.current_path = current_path;
                    }
                    CleanEvent::Finished {
                        freed_bytes,
                        removed_paths,
                        errors,
                        cancelled,
                    } => {
                        clean_done =
                            Some((worker.mode, freed_bytes, removed_paths, errors, cancelled));
                    }
                }
            }
        }

        if let Some((mode, freed_bytes, removed_paths, errors, cancelled)) = clean_done {
            self.clean_worker = None;
            let removed_set: HashSet<PathBuf> = removed_paths.into_iter().collect();
            if mode != DeleteMode::DryRun {
                let mut i = 0;
                while i < self.artifacts.len() {
                    if removed_set.contains(&self.artifacts[i].path) {
                        self.artifacts.swap_remove(i);
                        self.row_caches.swap_remove(i);
                    } else {
                        i += 1;
                    }
                }
                for p in &removed_set {
                    self.fs_cache.remove(p);
                }
                if let Some(ref insp) = self.inspected_path {
                    if removed_set.contains(insp) {
                        self.inspected_path = None;
                        self.flat_dep_rows.clear();
                        self.flat_fs_rows.clear();
                    }
                }
            }
            for p in &removed_set {
                self.selected_paths.remove(p);
            }
            if mode != DeleteMode::DryRun {
                self.total_freed_bytes = self.total_freed_bytes.saturating_add(freed_bytes);
            }

            let action_word = match mode {
                DeleteMode::DryRun => "[DRY-RUN] Would reclaim",
                DeleteMode::Trash => "Moved to Trash — freed",
                DeleteMode::Permanent => "Permanently deleted — freed",
            };
            let suffix = if cancelled {
                " (cancelled early)"
            } else if !errors.is_empty() {
                " (some paths failed)"
            } else {
                ""
            };
            self.status_banner = Some(StatusBanner {
                message: format!(
                    "{action_word} {} across {} items{suffix}.",
                    format_size(freed_bytes),
                    removed_set.len()
                ),
                is_error: !errors.is_empty(),
            });
            self.rebuild_view();
        }
    }

    pub fn rebuild_view(&mut self) {
        let q = self.search_query.trim().to_ascii_lowercase();
        let min_size = self.config.min_size_bytes;
        let stale_only = self.config.stale_only_30d;

        let mut indices: Vec<usize> = self
            .artifacts
            .iter()
            .enumerate()
            .filter(|&(idx, a)| {
                if !self.enabled_ecosystems.contains(&a.ecosystem) {
                    return false;
                }
                if a.size_bytes < min_size {
                    return false;
                }
                if stale_only && a.kind == ArtifactKind::ProjectArtifact && a.age_days < 30 {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                self.row_caches[idx].lower_haystack.contains(&q)
            })
            .map(|(i, _)| i)
            .collect();

        indices.sort_by(|&ia, &ib| {
            let a = &self.artifacts[ia];
            let b = &self.artifacts[ib];
            let ord = match self.sort_col {
                SortColumn::Size => a.size_bytes.cmp(&b.size_bytes),
                SortColumn::Age => a.age_days.cmp(&b.age_days),
                SortColumn::Ecosystem => a
                    .ecosystem
                    .cmp(&b.ecosystem)
                    .then_with(|| a.size_bytes.cmp(&b.size_bytes)),
                SortColumn::Name => a
                    .project_name
                    .to_ascii_lowercase()
                    .cmp(&b.project_name.to_ascii_lowercase()),
            };
            if self.sort_desc {
                ord.reverse()
            } else {
                ord
            }
        });

        self.filtered_indices = indices;
        self.recompute_cached_stats();
    }

    pub fn recompute_cached_stats(&mut self) {
        let mut reclaimable = 0u64;
        let mut max_size = 1u64;
        let mut totals: HashMap<Ecosystem, u64> = HashMap::new();

        for &i in &self.filtered_indices {
            let a = &self.artifacts[i];
            reclaimable = reclaimable.saturating_add(a.size_bytes);
            if a.size_bytes > max_size {
                max_size = a.size_bytes;
            }
            *totals.entry(a.ecosystem).or_insert(0) += a.size_bytes;
        }

        let mut breakdown: Vec<(Ecosystem, u64)> =
            totals.into_iter().filter(|&(_, b)| b > 0).collect();
        breakdown.sort_by_key(|&(_, b)| std::cmp::Reverse(b));

        self.cached_reclaimable = reclaimable;
        self.cached_max_size = max_size;
        self.cached_breakdown = breakdown;
        self.recompute_selection_stats();
    }

    pub fn recompute_selection_stats(&mut self) {
        let mut count = 0usize;
        let mut bytes = 0u64;
        for a in &self.artifacts {
            if self.selected_paths.contains(&a.path) {
                count += 1;
                bytes = bytes.saturating_add(a.size_bytes);
            }
        }
        self.cached_selected_count = count;
        self.cached_selected_bytes = bytes;
    }

    pub fn set_sort(&mut self, col: SortColumn) {
        if self.sort_col == col {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort_col = col;
            self.sort_desc = matches!(col, SortColumn::Size | SortColumn::Age);
        }
        self.rebuild_view();
    }

    pub fn toggle_select_path(&mut self, path: PathBuf, selected: bool) {
        if selected {
            self.selected_paths.insert(path);
        } else {
            self.selected_paths.remove(&path);
        }
        self.recompute_selection_stats();
    }

    pub fn select_all_visible(&mut self) {
        for &i in &self.filtered_indices {
            self.selected_paths.insert(self.artifacts[i].path.clone());
        }
        self.recompute_selection_stats();
    }

    pub fn select_stale_visible(&mut self, min_days: u64) {
        for &i in &self.filtered_indices {
            let a = &self.artifacts[i];
            if a.kind == ArtifactKind::ProjectArtifact && a.age_days >= min_days {
                self.selected_paths.insert(a.path.clone());
            }
        }
        self.recompute_selection_stats();
    }

    pub fn clear_selection(&mut self) {
        self.selected_paths.clear();
        self.recompute_selection_stats();
    }

    pub fn inspected_index(&self) -> Option<usize> {
        let path = self.inspected_path.as_ref()?;
        self.artifacts.iter().position(|a| &a.path == path)
    }

    pub fn inspected_artifact(&self) -> Option<&Artifact> {
        self.inspected_index().and_then(|i| self.artifacts.get(i))
    }
}

impl eframe::App for WorkbenchApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll_workers();

        if self.scan_worker.is_some() || self.clean_worker.is_some() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }

        ui::render_workbench(self, ctx);
    }
}

fn fnv_step(hash: u64, val: u64) -> u64 {
    (hash ^ val).wrapping_mul(0x0000_0100_0000_01b3)
}

fn format_pct(frac: f32) -> String {
    let pct = frac * 100.0;
    if pct >= 10.0 {
        format!("{pct:.0}%")
    } else if pct >= 0.1 {
        format!("{pct:.1}%")
    } else if pct > 0.0 {
        "<0.1%".to_string()
    } else {
        "0%".to_string()
    }
}

fn format_node_label(
    node: &devsweep_core::deps::DepNode,
    is_cycle: bool,
    is_deduped: bool,
) -> String {
    let mut s = String::with_capacity(node.name.len() + node.version.len() + 24);
    s.push_str(&node.name);
    if !node.version.is_empty() {
        s.push('@');
        s.push_str(&node.version);
    }
    if node.is_workspace_member {
        s.push_str(" [workspace]");
    } else if node.is_dev {
        s.push_str(" [dev]");
    }
    if is_cycle {
        s.push_str(" (cycle)");
    } else if is_deduped {
        s.push_str(" (*)");
    } else if !node.children.is_empty() {
        s.push_str(&format!(" ({})", node.children.len()));
    }
    s
}
