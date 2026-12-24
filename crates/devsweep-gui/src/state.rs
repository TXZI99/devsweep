use crate::ui;
use devsweep_core::cleaner::{clean_batch_streaming, CleanEvent, DeleteMode};
use devsweep_core::config::{AppConfig, ScanRootConfig};
use devsweep_core::deps::{analyze_project_dependencies, DepGraph};
use devsweep_core::rules::{format_size, ArtifactKind, Ecosystem};
use devsweep_core::scanner::{scan_multi, Artifact, ScanEvent, ScanOptions};
use egui::Context;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Size,
    Age,
    Ecosystem,
    Name,
}

#[derive(Debug, Clone)]
pub enum DepLoadState {
    Loading,
    Ready(Arc<DepGraph>),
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

pub struct StatusBanner {
    pub message: String,
    pub is_error: bool,
}

pub struct WorkbenchApp {
    pub config: AppConfig,

    // Discovered items & view state
    pub artifacts: Vec<Artifact>,
    pub filtered_indices: Vec<usize>,
    pub selected_paths: HashSet<PathBuf>,
    pub inspected_path: Option<PathBuf>,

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

    // Inspector UI state
    pub dep_search_query: String,
    pub inspector_open: bool,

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
        let enabled_ecosystems: HashSet<Ecosystem> = Ecosystem::ALL.iter().copied().collect();

        Self {
            config,
            artifacts: Vec::new(),
            filtered_indices: Vec::new(),
            selected_paths: HashSet::new(),
            inspected_path: None,
            search_query: String::new(),
            enabled_ecosystems,
            sort_col: SortColumn::Size,
            sort_desc: true,
            scan_worker: None,
            clean_worker: None,
            dep_cache: HashMap::new(),
            dep_rx: Some(dep_rx),
            dep_tx,
            dep_search_query: String::new(),
            inspector_open: true,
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

        self.artifacts.clear();
        self.filtered_indices.clear();
        self.selected_paths.clear();
        self.inspected_path = None;
        self.dep_cache.clear();
        self.status_banner = None;
        self.last_scan_elapsed = None;

        let options = ScanOptions {
            min_size_bytes: 0, // Apply UI filters live without rescanning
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

    pub fn request_dep_analysis(&mut self, artifact: &Artifact, ctx: &Context) {
        if artifact.kind != ArtifactKind::ProjectArtifact {
            return;
        }
        let key = (artifact.project_root.clone(), artifact.ecosystem);
        if self.dep_cache.contains_key(&key) {
            return;
        }

        self.dep_cache.insert(key.clone(), DepLoadState::Loading);
        let tx = self.dep_tx.clone();
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let graph = analyze_project_dependencies(&key.0, key.1);
            let _ = tx.send((key, Arc::new(graph)));
            ctx_clone.request_repaint();
        });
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
        if let Some(ref rx) = self.dep_rx {
            while let Ok((key, graph)) = rx.try_recv() {
                self.dep_cache.insert(key, DepLoadState::Ready(graph));
            }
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
                self.artifacts.retain(|a| !removed_set.contains(&a.path));
                if let Some(ref insp) = self.inspected_path {
                    if removed_set.contains(insp) {
                        self.inspected_path = None;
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
            .filter(|(_, a)| {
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
                a.path.to_string_lossy().to_ascii_lowercase().contains(&q)
                    || a.project_name.to_ascii_lowercase().contains(&q)
                    || a.ecosystem.label().to_ascii_lowercase().contains(&q)
                    || a.artifact_name.to_ascii_lowercase().contains(&q)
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

    pub fn total_reclaimable(&self) -> u64 {
        self.filtered_indices
            .iter()
            .map(|&i| self.artifacts[i].size_bytes)
            .sum()
    }

    pub fn selected_stats(&self) -> (usize, u64) {
        let mut count = 0usize;
        let mut bytes = 0u64;
        for a in &self.artifacts {
            if self.selected_paths.contains(&a.path) {
                count += 1;
                bytes = bytes.saturating_add(a.size_bytes);
            }
        }
        (count, bytes)
    }

    pub fn select_all_visible(&mut self) {
        for &i in &self.filtered_indices {
            self.selected_paths.insert(self.artifacts[i].path.clone());
        }
    }

    pub fn select_stale_visible(&mut self, min_days: u64) {
        for &i in &self.filtered_indices {
            let a = &self.artifacts[i];
            if a.kind == ArtifactKind::ProjectArtifact && a.age_days >= min_days {
                self.selected_paths.insert(a.path.clone());
            }
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected_paths.clear();
    }

    pub fn inspected_artifact(&self) -> Option<&Artifact> {
        let path = self.inspected_path.as_ref()?;
        self.artifacts.iter().find(|a| &a.path == path)
    }

    pub fn ecosystem_breakdown(&self) -> Vec<(Ecosystem, u64)> {
        let mut totals: HashMap<Ecosystem, u64> = HashMap::new();
        for &i in &self.filtered_indices {
            let a = &self.artifacts[i];
            *totals.entry(a.ecosystem).or_insert(0) += a.size_bytes;
        }
        let mut list: Vec<(Ecosystem, u64)> = totals.into_iter().filter(|&(_, b)| b > 0).collect();
        list.sort_by_key(|&(_, b)| std::cmp::Reverse(b));
        list
    }
}

impl eframe::App for WorkbenchApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll_workers();

        if self.scan_worker.is_some() || self.clean_worker.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        ui::render_workbench(self, ctx);
    }
}
