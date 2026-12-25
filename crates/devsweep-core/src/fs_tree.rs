use crate::scanner::scan_pool;
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_LARGEST_FILES: usize = 200;

/// Arena index into [`DirTree::nodes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FsNodeId(pub usize);

/// A file or subdirectory entry inside an inspected artifact/cache directory.
#[derive(Debug, Clone)]
pub struct FsEntry {
    pub id: FsNodeId,
    pub parent: Option<FsNodeId>,
    pub name: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub file_count: u64,
    pub children: Vec<FsNodeId>,
}

/// Arena-backed size-sorted directory tree with precomputed Top-N largest files.
#[derive(Debug, Clone)]
pub struct DirTree {
    pub root_path: PathBuf,
    pub total_bytes: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    pub roots: Vec<FsNodeId>,
    pub nodes: Vec<FsEntry>,
    pub largest_files: Vec<FsNodeId>,
    pub cancelled: bool,
}

impl DirTree {
    pub fn node(&self, id: FsNodeId) -> Option<&FsEntry> {
        self.nodes.get(id.0)
    }

    /// Returns `(exact_matches, visible_nodes)` where `visible_nodes` includes every
    /// matching file/folder plus every ancestor directory up to the root.
    pub fn matching_nodes(&self, query: &str) -> (HashSet<FsNodeId>, HashSet<FsNodeId>) {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return (HashSet::new(), HashSet::new());
        }

        let mut matches = HashSet::new();
        let mut visible = HashSet::new();

        for entry in &self.nodes {
            if entry.name.to_ascii_lowercase().contains(&q)
                || entry.rel_path.to_ascii_lowercase().contains(&q)
            {
                matches.insert(entry.id);
                let mut cursor = Some(entry.id);
                while let Some(id) = cursor {
                    if !visible.insert(id) {
                        break;
                    }
                    cursor = self.node(id).and_then(|n| n.parent);
                }
            }
        }

        (matches, visible)
    }
}

/// Temporary recursive builder node used during parallel bottom-up traversal.
struct RawNode {
    name: String,
    rel_path: String,
    is_dir: bool,
    size_bytes: u64,
    file_count: u64,
    children: Vec<RawNode>,
}

/// Scans `root` in parallel on the bounded `scan_pool()`, computing exact bottom-up
/// directory sizes, sorting every directory largest-first, and collecting the Top 200
/// heaviest files. Symlinks are skipped and `cancel` is polled throughout.
pub fn inspect_dir_tree(root: &Path, cancel: &AtomicBool) -> DirTree {
    let raw_children = scan_pool().install(|| build_children(root, "", cancel));
    let cancelled = cancel.load(Ordering::Relaxed);

    let mut nodes: Vec<FsEntry> = Vec::new();
    let mut roots: Vec<FsNodeId> = Vec::with_capacity(raw_children.len());
    let mut all_file_ids: Vec<FsNodeId> = Vec::new();
    let mut total_bytes = 0u64;
    let mut total_files = 0u64;
    let mut total_dirs = 0u64;

    for child in raw_children {
        total_bytes = total_bytes.saturating_add(child.size_bytes);
        total_files = total_files.saturating_add(child.file_count);
        let id = flatten_into_arena(child, None, &mut nodes, &mut all_file_ids, &mut total_dirs);
        roots.push(id);
    }

    // Select Top N largest files in O(N) average time without sorting all files.
    let cmp_desc = |a: &FsNodeId, b: &FsNodeId| {
        let sa = nodes.get(a.0).map_or(0, |n| n.size_bytes);
        let sb = nodes.get(b.0).map_or(0, |n| n.size_bytes);
        sb.cmp(&sa).then_with(|| {
            let na = nodes.get(a.0).map_or("", |n| n.rel_path.as_str());
            let nb = nodes.get(b.0).map_or("", |n| n.rel_path.as_str());
            na.cmp(nb)
        })
    };

    if all_file_ids.len() > MAX_LARGEST_FILES {
        all_file_ids.select_nth_unstable_by(MAX_LARGEST_FILES, cmp_desc);
        all_file_ids.truncate(MAX_LARGEST_FILES);
    }
    all_file_ids.sort_by(cmp_desc);

    DirTree {
        root_path: root.to_path_buf(),
        total_bytes,
        total_files,
        total_dirs,
        roots,
        nodes,
        largest_files: all_file_ids,
        cancelled,
    }
}

fn build_children(dir: &Path, rel_prefix: &str, cancel: &AtomicBool) -> Vec<RawNode> {
    if cancel.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut file_nodes = Vec::new();
    let mut subdirs: Vec<(PathBuf, String, String)> = Vec::new();

    for entry in read_dir.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }

        let name = entry.file_name().to_string_lossy().into_owned();
        let rel_path = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{rel_prefix}/{name}")
        };

        if ft.is_file() {
            let size_bytes = entry.metadata().map_or(0, |m| m.len());
            file_nodes.push(RawNode {
                name,
                rel_path,
                is_dir: false,
                size_bytes,
                file_count: 1,
                children: Vec::new(),
            });
        } else if ft.is_dir() {
            subdirs.push((entry.path(), name, rel_path));
        }
    }

    let dir_nodes: Vec<RawNode> = if subdirs.len() >= 4 {
        subdirs
            .into_par_iter()
            .filter_map(|(path, name, rel_path)| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let children = build_children(&path, &rel_path, cancel);
                let size_bytes = children
                    .iter()
                    .fold(0u64, |acc, c| acc.saturating_add(c.size_bytes));
                let file_count = children
                    .iter()
                    .fold(0u64, |acc, c| acc.saturating_add(c.file_count));
                Some(RawNode {
                    name,
                    rel_path,
                    is_dir: true,
                    size_bytes,
                    file_count,
                    children,
                })
            })
            .collect()
    } else {
        let mut out = Vec::with_capacity(subdirs.len());
        for (path, name, rel_path) in subdirs {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let children = build_children(&path, &rel_path, cancel);
            let size_bytes = children
                .iter()
                .fold(0u64, |acc, c| acc.saturating_add(c.size_bytes));
            let file_count = children
                .iter()
                .fold(0u64, |acc, c| acc.saturating_add(c.file_count));
            out.push(RawNode {
                name,
                rel_path,
                is_dir: true,
                size_bytes,
                file_count,
                children,
            });
        }
        out
    };

    let mut all = file_nodes;
    all.extend(dir_nodes);
    all.sort_by(|a, b| {
        b.size_bytes.cmp(&a.size_bytes).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    all
}

fn flatten_into_arena(
    raw: RawNode,
    parent: Option<FsNodeId>,
    nodes: &mut Vec<FsEntry>,
    all_file_ids: &mut Vec<FsNodeId>,
    total_dirs: &mut u64,
) -> FsNodeId {
    let id = FsNodeId(nodes.len());
    let is_dir = raw.is_dir;
    if is_dir {
        *total_dirs = total_dirs.saturating_add(1);
    } else {
        all_file_ids.push(id);
    }

    // Reserve slot first so children get sequential indices after their parent.
    nodes.push(FsEntry {
        id,
        parent,
        name: raw.name,
        rel_path: raw.rel_path,
        is_dir,
        size_bytes: raw.size_bytes,
        file_count: raw.file_count,
        children: Vec::with_capacity(raw.children.len()),
    });

    let mut child_ids = Vec::with_capacity(raw.children.len());
    for child in raw.children {
        let cid = flatten_into_arena(child, Some(id), nodes, all_file_ids, total_dirs);
        child_ids.push(cid);
    }
    nodes[id.0].children = child_ids;
    id
}
