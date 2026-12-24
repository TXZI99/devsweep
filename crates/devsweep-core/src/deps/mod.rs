pub mod cargo;
pub mod fallback;
pub mod npm;
pub mod python;

use crate::rules::Ecosystem;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

/// Arena index of a node in [`DepGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub usize);

/// Indicates how a [`DepGraph`] was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepSource {
    CargoLock,
    PackageLockJson,
    UvLock,
    PoetryLock,
    ManifestOnly(&'static str),
    None,
}

impl DepSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::CargoLock => "Cargo.lock",
            Self::PackageLockJson => "package-lock.json",
            Self::UvLock => "uv.lock",
            Self::PoetryLock => "poetry.lock",
            Self::ManifestOnly(file) => file,
            Self::None => "No manifest",
        }
    }

    pub fn is_lockfile(self) -> bool {
        matches!(
            self,
            Self::CargoLock | Self::PackageLockJson | Self::UvLock | Self::PoetryLock
        )
    }
}

/// A single package/crate node inside a dependency graph.
#[derive(Debug, Clone)]
pub struct DepNode {
    pub id: NodeId,
    pub name: String,
    pub version: String,
    pub is_direct: bool,
    pub is_dev: bool,
    pub is_workspace_member: bool,
    pub children: Vec<NodeId>,
    pub parents: Vec<NodeId>,
}

/// Arena-backed directed dependency graph with cycle-safe query helpers.
#[derive(Debug, Clone)]
pub struct DepGraph {
    pub source: DepSource,
    pub project_root: PathBuf,
    pub roots: Vec<NodeId>,
    pub nodes: Vec<DepNode>,
    pub direct_count: usize,
    pub transitive_count: usize,
    pub notes: Option<String>,
}

impl DepGraph {
    pub fn empty(project_root: PathBuf, note: impl Into<String>) -> Self {
        Self {
            source: DepSource::None,
            project_root,
            roots: Vec::new(),
            nodes: Vec::new(),
            direct_count: 0,
            transitive_count: 0,
            notes: Some(note.into()),
        }
    }

    pub fn node(&self, id: NodeId) -> Option<&DepNode> {
        self.nodes.get(id.0)
    }

    pub fn total_packages(&self) -> usize {
        self.nodes.len()
    }

    /// Returns `(exact_matches, visible_nodes)` where `visible_nodes` includes every
    /// matching node plus every ancestor on a path from any root down to that match.
    /// Runs in O(V + E) and is strictly cycle-safe.
    pub fn matching_subgraph(&self, query: &str) -> (HashSet<NodeId>, HashSet<NodeId>) {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return (HashSet::new(), HashSet::new());
        }

        let mut matches = HashSet::new();
        let mut visible = HashSet::new();
        let mut queue = VecDeque::new();

        for node in &self.nodes {
            if node.name.to_ascii_lowercase().contains(&q)
                || node.version.to_ascii_lowercase().contains(&q)
            {
                matches.insert(node.id);
                if visible.insert(node.id) {
                    queue.push_back(node.id);
                }
            }
        }

        while let Some(curr) = queue.pop_front() {
            if let Some(node) = self.node(curr) {
                for &parent in &node.parents {
                    if visible.insert(parent) {
                        queue.push_back(parent);
                    }
                }
            }
        }

        (matches, visible)
    }

    /// Returns formatted `"name@version"` labels of nodes that directly depend on `id`.
    pub fn parent_labels(&self, id: NodeId) -> Vec<String> {
        let Some(node) = self.node(id) else {
            return Vec::new();
        };
        node.parents
            .iter()
            .filter_map(|&pid| self.node(pid))
            .map(|p| {
                if p.version.is_empty() {
                    p.name.clone()
                } else {
                    format!("{}@{}", p.name, p.version)
                }
            })
            .collect()
    }
}

/// Internal deduplicating builder shared by all lockfile & manifest parsers.
pub(crate) struct GraphBuilder {
    source: DepSource,
    project_root: PathBuf,
    nodes: Vec<DepNode>,
    key_to_id: HashMap<String, NodeId>,
    roots: Vec<NodeId>,
    root_set: HashSet<NodeId>,
    notes: Option<String>,
}

impl GraphBuilder {
    pub fn new(source: DepSource, project_root: PathBuf) -> Self {
        Self::with_capacity(source, project_root, 0)
    }

    pub fn with_capacity(source: DepSource, project_root: PathBuf, cap: usize) -> Self {
        Self {
            source,
            project_root,
            nodes: Vec::with_capacity(cap),
            key_to_id: HashMap::with_capacity(cap),
            roots: Vec::new(),
            root_set: HashSet::new(),
            notes: None,
        }
    }

    pub fn set_note(&mut self, note: impl Into<String>) {
        self.notes = Some(note.into());
    }

    pub fn get_or_insert(
        &mut self,
        key: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
    ) -> NodeId {
        let key_str = key.into();
        if let Some(&id) = self.key_to_id.get(&key_str) {
            return id;
        }
        let id = NodeId(self.nodes.len());
        self.nodes.push(DepNode {
            id,
            name: name.into(),
            version: version.into(),
            is_direct: false,
            is_dev: false,
            is_workspace_member: false,
            children: Vec::new(),
            parents: Vec::new(),
        });
        self.key_to_id.insert(key_str, id);
        id
    }

    pub fn mark_direct(&mut self, id: NodeId, is_dev: bool) {
        if let Some(node) = self.nodes.get_mut(id.0) {
            node.is_direct = true;
            if is_dev {
                node.is_dev = true;
            }
        }
        if self.root_set.insert(id) {
            self.roots.push(id);
        }
    }

    pub fn mark_workspace_member(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.get_mut(id.0) {
            node.is_workspace_member = true;
            node.is_direct = true;
        }
        if self.root_set.insert(id) {
            self.roots.push(id);
        }
    }

    pub fn add_edge(&mut self, parent: NodeId, child: NodeId) {
        if parent == child {
            return;
        }
        if let Some(p) = self.nodes.get_mut(parent.0) {
            if !p.children.contains(&child) {
                p.children.push(child);
            }
        }
        if let Some(c) = self.nodes.get_mut(child.0) {
            if !c.parents.contains(&parent) {
                c.parents.push(parent);
            }
        }
    }

    pub fn finish(mut self) -> DepGraph {
        // Precompute compact sort keys once (avoids deep-cloning the entire node arena).
        let keys: Vec<(bool, bool, String, String)> = self
            .nodes
            .iter()
            .map(|n| {
                (
                    !n.is_workspace_member,
                    n.is_dev,
                    n.name.to_ascii_lowercase(),
                    n.version.clone(),
                )
            })
            .collect();

        self.roots.sort_by(|&a, &b| keys[a.0].cmp(&keys[b.0]));
        for node in &mut self.nodes {
            node.children.sort_by(|&a, &b| keys[a.0].cmp(&keys[b.0]));
        }

        // Count direct vs transitive accurately via BFS from roots.
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        let mut direct_count = 0usize;
        let mut transitive_count = 0usize;

        for &root in &self.roots {
            if visited.insert(root) {
                if let Some(node) = self.nodes.get(root.0) {
                    if !node.is_workspace_member {
                        direct_count += 1;
                    }
                    for &child in &node.children {
                        if node.is_workspace_member {
                            // Children of a workspace member are direct dependencies of that member.
                            if let Some(c) = self.nodes.get(child.0) {
                                if !c.is_workspace_member && visited.insert(child) {
                                    direct_count += 1;
                                    queue.push_back(child);
                                }
                            }
                        } else if visited.insert(child) {
                            transitive_count += 1;
                            queue.push_back(child);
                        }
                    }
                }
            }
        }

        while let Some(curr) = queue.pop_front() {
            if let Some(node) = self.nodes.get(curr.0) {
                for &child in &node.children {
                    if visited.insert(child) {
                        transitive_count += 1;
                        queue.push_back(child);
                    }
                }
            }
        }

        DepGraph {
            source: self.source,
            project_root: self.project_root,
            roots: self.roots,
            nodes: self.nodes,
            direct_count,
            transitive_count,
            notes: self.notes,
        }
    }
}

/// Analyzes dependencies for a project directory using the best available lockfile parser,
/// falling back cleanly to manifest parsing when no lockfile exists.
pub fn analyze_project_dependencies(project_root: &Path, ecosystem: Ecosystem) -> DepGraph {
    match ecosystem {
        Ecosystem::Rust => cargo::parse_rust_deps(project_root),
        Ecosystem::Node => npm::parse_node_deps(project_root),
        Ecosystem::Python => python::parse_python_deps(project_root),
        other => fallback::parse_manifest_fallback(project_root, other),
    }
}
