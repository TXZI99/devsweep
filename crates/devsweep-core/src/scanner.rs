use crate::caches::discover_global_caches;
use crate::rules::{age_in_days, match_artifact, should_skip_dir, ArtifactKind, Ecosystem};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// Dedicated bounded Rayon pool leaving at least 1 core free so desktop UI stays silky smooth.
pub(crate) fn scan_pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let threads = cores.saturating_sub(1).clamp(1, 8);
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("devsweep-scan-{i}"))
            .build()
            .unwrap_or_else(|_| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(2)
                    .build()
                    .unwrap_or_else(|_| unreachable!("minimal 2-thread rayon pool"))
            })
    })
}

/// A discovered developer build/dependency artifact or global developer cache.
#[derive(Debug, Clone, Serialize)]
pub struct Artifact {
    pub path: PathBuf,
    pub project_root: PathBuf,
    pub project_name: String,
    pub artifact_name: String,
    pub ecosystem: Ecosystem,
    pub kind: ArtifactKind,
    pub size_bytes: u64,
    pub file_count: u64,
    pub age_days: u64,
    #[serde(skip)]
    pub last_modified: SystemTime,
}

/// Filtering and behavior options for a scan.
#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    pub min_size_bytes: u64,
    pub older_than_days: Option<u64>,
    pub ecosystems: Option<HashSet<Ecosystem>>,
    pub max_depth: Option<usize>,
    pub include_global_caches: bool,
}

/// Live atomic counters shared between the scanner and callers.
#[derive(Debug, Default)]
pub struct ScanProgress {
    pub dirs_scanned: AtomicUsize,
    pub artifacts_found: AtomicUsize,
    pub total_bytes: AtomicU64,
    pub done: AtomicBool,
}

impl ScanProgress {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
}

#[derive(Debug, Clone)]
pub struct ScanResult {
    pub artifacts: Vec<Artifact>,
    pub dirs_scanned: usize,
    pub elapsed: Duration,
    pub cancelled: bool,
}

/// Streaming events emitted during `scan_multi_streaming`.
#[derive(Debug, Clone)]
pub enum ScanEvent {
    Progress {
        dirs_scanned: usize,
        artifacts_found: usize,
        total_bytes: u64,
    },
    ArtifactFound(Artifact),
    Finished {
        dirs_scanned: usize,
        elapsed: Duration,
        cancelled: bool,
    },
}

/// Removes duplicate and nested root paths so overlapping selections are never double-scanned.
pub fn deduplicate_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut normalized: Vec<PathBuf> = roots
        .iter()
        .filter(|p| p.is_dir())
        .map(|p| p.canonicalize().unwrap_or_else(|_| p.clone()))
        .collect();

    // Sort shortest component paths first so parent directories precede their descendants.
    normalized.sort_by_key(|p| p.components().count());

    let mut result: Vec<PathBuf> = Vec::new();
    for path in normalized {
        if !result.iter().any(|existing| path.starts_with(existing)) {
            result.push(path);
        }
    }
    result
}

/// Convenience wrapper for single-directory synchronous scanning.
pub fn scan_directory(
    root: &Path,
    options: &ScanOptions,
    progress: Option<Arc<ScanProgress>>,
) -> ScanResult {
    let cancel = Arc::new(AtomicBool::new(false));
    scan_multi(&[root.to_path_buf()], options, progress, cancel, None)
}

/// Runs a multi-root parallel scan with optional streaming channel and cancellation token.
pub fn scan_multi(
    roots: &[PathBuf],
    options: &ScanOptions,
    progress: Option<Arc<ScanProgress>>,
    cancel: Arc<AtomicBool>,
    event_tx: Option<Sender<ScanEvent>>,
) -> ScanResult {
    let start = Instant::now();
    let progress = progress.unwrap_or_default();
    let deduped_roots = deduplicate_roots(roots);
    let candidates: Mutex<Vec<(PathBuf, Ecosystem)>> = Mutex::new(Vec::new());

    let mut artifacts = scan_pool().install(|| {
        // Phase 1: Walk all root folders in parallel to discover candidate artifact directories.
        deduped_roots.par_iter().for_each(|root| {
            walk_parallel(
                root,
                0,
                options.max_depth,
                &candidates,
                &progress,
                &cancel,
                event_tx.as_ref(),
            );
        });

        let raw_candidates = candidates.into_inner().unwrap_or_default();
        let seen_paths: Mutex<HashSet<PathBuf>> = Mutex::new(HashSet::new());

        // Phase 2: Measure project artifacts in parallel and stream them immediately as they finish.
        let mut artifacts: Vec<Artifact> = raw_candidates
            .into_par_iter()
            .filter(|(_, eco)| {
                options
                    .ecosystems
                    .as_ref()
                    .is_none_or(|allowed| allowed.contains(eco))
            })
            .filter_map(|(path, ecosystem)| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }

                let canon = path.canonicalize().unwrap_or_else(|_| path.clone());
                if let Ok(mut seen) = seen_paths.lock() {
                    if !seen.insert(canon) {
                        return None;
                    }
                }

                let (size_bytes, file_count) = compute_dir_size(&path, &cancel);
                if cancel.load(Ordering::Relaxed) || size_bytes < options.min_size_bytes {
                    return None;
                }

                let parent = path.parent().unwrap_or(&path);
                let last_modified = project_last_modified(parent, &path);
                let age_days = age_in_days(last_modified);

                if let Some(min_days) = options.older_than_days {
                    if age_days < min_days {
                        return None;
                    }
                }

                let project_name = parent
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown")
                    .to_string();

                let artifact_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();

                let artifact = Artifact {
                    path: path.clone(),
                    project_root: parent.to_path_buf(),
                    project_name,
                    artifact_name,
                    ecosystem,
                    kind: ArtifactKind::ProjectArtifact,
                    size_bytes,
                    file_count,
                    age_days,
                    last_modified,
                };

                let found = progress.artifacts_found.fetch_add(1, Ordering::Relaxed) + 1;
                let total = progress
                    .total_bytes
                    .fetch_add(size_bytes, Ordering::Relaxed)
                    + size_bytes;
                if let Some(ref tx) = event_tx {
                    let _ = tx.send(ScanEvent::ArtifactFound(artifact.clone()));
                    let _ = tx.send(ScanEvent::Progress {
                        dirs_scanned: progress.dirs_scanned.load(Ordering::Relaxed),
                        artifacts_found: found,
                        total_bytes: total,
                    });
                }

                Some(artifact)
            })
            .collect();

        // Phase 3: Optional Global Developer Caches discovery.
        if options.include_global_caches && !cancel.load(Ordering::Relaxed) {
            let cache_candidates = discover_global_caches();
            let cache_artifacts: Vec<Artifact> = cache_candidates
                .into_par_iter()
                .filter(|c| {
                    options
                        .ecosystems
                        .as_ref()
                        .is_none_or(|allowed| allowed.contains(&c.ecosystem))
                })
                .filter_map(|c| {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    let canon = c.path.canonicalize().unwrap_or_else(|_| c.path.clone());
                    if let Ok(mut seen) = seen_paths.lock() {
                        if !seen.insert(canon) {
                            return None;
                        }
                    }

                    let (size_bytes, file_count) = compute_dir_size(&c.path, &cancel);
                    if cancel.load(Ordering::Relaxed)
                        || size_bytes == 0
                        || size_bytes < options.min_size_bytes
                    {
                        return None;
                    }

                    let last_modified = fs::metadata(&c.path)
                        .and_then(|m| m.modified())
                        .unwrap_or(SystemTime::UNIX_EPOCH);
                    let age_days = age_in_days(last_modified);

                    let artifact_name = c
                        .path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("cache")
                        .to_string();

                    let artifact = Artifact {
                        path: c.path.clone(),
                        project_root: c.path,
                        project_name: c.label,
                        artifact_name,
                        ecosystem: c.ecosystem,
                        kind: ArtifactKind::GlobalCache,
                        size_bytes,
                        file_count,
                        age_days,
                        last_modified,
                    };

                    let found = progress.artifacts_found.fetch_add(1, Ordering::Relaxed) + 1;
                    let total = progress
                        .total_bytes
                        .fetch_add(size_bytes, Ordering::Relaxed)
                        + size_bytes;
                    if let Some(ref tx) = event_tx {
                        let _ = tx.send(ScanEvent::ArtifactFound(artifact.clone()));
                        let _ = tx.send(ScanEvent::Progress {
                            dirs_scanned: progress.dirs_scanned.load(Ordering::Relaxed),
                            artifacts_found: found,
                            total_bytes: total,
                        });
                    }

                    Some(artifact)
                })
                .collect();

            artifacts.extend(cache_artifacts);
        }

        artifacts
    });

    artifacts.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    let cancelled = cancel.load(Ordering::Relaxed);
    let dirs_scanned = progress.dirs_scanned.load(Ordering::Relaxed);
    let elapsed = start.elapsed();
    progress.done.store(true, Ordering::Relaxed);

    if let Some(ref tx) = event_tx {
        let _ = tx.send(ScanEvent::Finished {
            dirs_scanned,
            elapsed,
            cancelled,
        });
    }

    ScanResult {
        artifacts,
        dirs_scanned,
        elapsed,
        cancelled,
    }
}

fn walk_parallel(
    dir: &Path,
    depth: usize,
    max_depth: Option<usize>,
    candidates: &Mutex<Vec<(PathBuf, Ecosystem)>>,
    progress: &Arc<ScanProgress>,
    cancel: &Arc<AtomicBool>,
    event_tx: Option<&Sender<ScanEvent>>,
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    if let Some(max) = max_depth {
        if depth > max {
            return;
        }
    }

    let dirs = progress.dirs_scanned.fetch_add(1, Ordering::Relaxed) + 1;
    if dirs.is_multiple_of(128) {
        if let Some(tx) = event_tx {
            let _ = tx.send(ScanEvent::Progress {
                dirs_scanned: dirs,
                artifacts_found: progress.artifacts_found.load(Ordering::Relaxed),
                total_bytes: progress.total_bytes.load(Ordering::Relaxed),
            });
        }
    }

    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };

    let mut subdirs = Vec::new();
    for entry in read_dir.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }

        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };

        if should_skip_dir(name_str) {
            continue;
        }

        let path = entry.path();
        if let Some(ecosystem) = match_artifact(name_str, dir) {
            if let Ok(mut guard) = candidates.lock() {
                guard.push((path, ecosystem));
            }
            // Prune matched artifact directories immediately.
            continue;
        }

        subdirs.push(path);
    }

    subdirs.into_par_iter().for_each(|sub| {
        walk_parallel(
            &sub,
            depth + 1,
            max_depth,
            candidates,
            progress,
            cancel,
            event_tx,
        );
    });
}

/// Computes total size in bytes and total file count of a directory recursively,
/// checking the cancellation token along the way.
pub fn compute_dir_size(path: &Path, cancel: &AtomicBool) -> (u64, u64) {
    if cancel.load(Ordering::Relaxed) {
        return (0, 0);
    }
    let Ok(read_dir) = fs::read_dir(path) else {
        return (0, 0);
    };

    let mut total_bytes = 0u64;
    let mut total_files = 0u64;
    let mut subdirs = Vec::new();

    for entry in read_dir.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return (0, 0);
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_file() {
            if let Ok(meta) = entry.metadata() {
                total_bytes = total_bytes.saturating_add(meta.len());
                total_files = total_files.saturating_add(1);
            }
        } else if ft.is_dir() {
            subdirs.push(entry.path());
        }
    }

    if subdirs.len() >= 4 {
        let (sub_bytes, sub_files) = subdirs
            .into_par_iter()
            .map(|p| compute_dir_size(&p, cancel))
            .reduce(
                || (0, 0),
                |a, b| (a.0.saturating_add(b.0), a.1.saturating_add(b.1)),
            );
        total_bytes = total_bytes.saturating_add(sub_bytes);
        total_files = total_files.saturating_add(sub_files);
    } else {
        for sub in subdirs {
            if cancel.load(Ordering::Relaxed) {
                return (0, 0);
            }
            let (b, f) = compute_dir_size(&sub, cancel);
            total_bytes = total_bytes.saturating_add(b);
            total_files = total_files.saturating_add(f);
        }
    }

    (total_bytes, total_files)
}

/// Estimates when the project was last touched by checking the most recent mtime
/// of files in the parent project directory (excluding the artifact itself).
fn project_last_modified(parent: &Path, artifact_path: &Path) -> SystemTime {
    let mut latest = fs::metadata(parent)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);

    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p == artifact_path {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if let Ok(modified) = meta.modified() {
                    if modified > latest {
                        latest = modified;
                    }
                }
            }
        }
    }

    latest
}
