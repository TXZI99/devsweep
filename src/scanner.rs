use crate::rules::{age_in_days, match_artifact, should_skip_dir, Ecosystem};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// A discovered developer build/dependency artifact directory.
#[derive(Debug, Clone, Serialize)]
pub struct Artifact {
    pub path: PathBuf,
    pub project_name: String,
    pub artifact_name: String,
    pub ecosystem: Ecosystem,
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
}

/// Live atomic counters shared between the scanner and the TUI.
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
}

/// Runs a parallel recursive scan from `root` and returns all matching artifacts
/// sorted by size (largest first).
pub fn scan_directory(
    root: &Path,
    options: &ScanOptions,
    progress: Option<Arc<ScanProgress>>,
) -> ScanResult {
    let start = Instant::now();
    let progress = progress.unwrap_or_default();
    let candidates: Mutex<Vec<(PathBuf, Ecosystem)>> = Mutex::new(Vec::new());

    walk_parallel(root, 0, options.max_depth, &candidates, &progress);

    let raw_candidates = candidates.into_inner().unwrap_or_default();

    // Compute sizes and metadata in parallel across all found artifact directories.
    let mut artifacts: Vec<Artifact> = raw_candidates
        .into_par_iter()
        .filter(|(_, eco)| {
            options
                .ecosystems
                .as_ref()
                .is_none_or(|allowed| allowed.contains(eco))
        })
        .filter_map(|(path, ecosystem)| {
            let (size_bytes, file_count) = compute_dir_size(&path);
            if size_bytes < options.min_size_bytes {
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

            progress.artifacts_found.fetch_add(1, Ordering::Relaxed);
            progress
                .total_bytes
                .fetch_add(size_bytes, Ordering::Relaxed);

            Some(Artifact {
                path,
                project_name,
                artifact_name,
                ecosystem,
                size_bytes,
                file_count,
                age_days,
                last_modified,
            })
        })
        .collect();

    artifacts.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    progress.done.store(true, Ordering::Relaxed);

    ScanResult {
        artifacts,
        dirs_scanned: progress.dirs_scanned.load(Ordering::Relaxed),
        elapsed: start.elapsed(),
    }
}

fn walk_parallel(
    dir: &Path,
    depth: usize,
    max_depth: Option<usize>,
    candidates: &Mutex<Vec<(PathBuf, Ecosystem)>>,
    progress: &Arc<ScanProgress>,
) {
    if let Some(max) = max_depth {
        if depth > max {
            return;
        }
    }

    progress.dirs_scanned.fetch_add(1, Ordering::Relaxed);

    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };

    let mut subdirs = Vec::new();
    for entry in read_dir.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        // Never follow symlinks to avoid cycles or deleting external targets.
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
            // Do not descend into matched artifact directories (avoids nested node_modules).
            continue;
        }

        subdirs.push(path);
    }

    subdirs.into_par_iter().for_each(|sub| {
        walk_parallel(&sub, depth + 1, max_depth, candidates, progress);
    });
}

/// Computes total size in bytes and total file count of a directory recursively.
pub fn compute_dir_size(path: &Path) -> (u64, u64) {
    let Ok(read_dir) = fs::read_dir(path) else {
        return (0, 0);
    };

    let mut total_bytes = 0u64;
    let mut total_files = 0u64;
    let mut subdirs = Vec::new();

    for entry in read_dir.flatten() {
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
            .map(|p| compute_dir_size(&p))
            .reduce(
                || (0, 0),
                |a, b| (a.0.saturating_add(b.0), a.1.saturating_add(b.1)),
            );
        total_bytes = total_bytes.saturating_add(sub_bytes);
        total_files = total_files.saturating_add(sub_files);
    } else {
        for sub in subdirs {
            let (b, f) = compute_dir_size(&sub);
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
