use crate::deps::{DepGraph, DepSource, GraphBuilder, NodeId};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

/// Parses Python project dependencies preferring `uv.lock` -> `poetry.lock`
/// -> `pyproject.toml` -> `requirements.txt`.
pub fn parse_python_deps(project_root: &Path) -> DepGraph {
    let uv_lock = project_root.join("uv.lock");
    if uv_lock.is_file() {
        if let Some(graph) = parse_uv_lock(&uv_lock, project_root) {
            return graph;
        }
    }

    let poetry_lock = project_root.join("poetry.lock");
    if poetry_lock.is_file() {
        if let Some(graph) = parse_poetry_lock(&poetry_lock, project_root) {
            return graph;
        }
    }

    let pyproject = project_root.join("pyproject.toml");
    if pyproject.is_file() {
        if let Some(graph) = parse_pyproject_fallback(&pyproject, project_root) {
            return graph;
        }
    }

    let reqs = project_root.join("requirements.txt");
    if reqs.is_file() {
        if let Some(graph) = parse_requirements_txt(&reqs, project_root) {
            return graph;
        }
    }

    DepGraph::empty(
        project_root.to_path_buf(),
        "No uv.lock, poetry.lock, pyproject.toml, or requirements.txt found",
    )
}

fn normalize_py_name(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace(['_', '.'], "-")
}

fn parse_uv_lock(lock_path: &Path, project_root: &Path) -> Option<DepGraph> {
    let content = fs::read_to_string(lock_path).ok()?;
    let value: toml::Value = toml::from_str(&content).ok()?;
    let packages = value.get("package")?.as_array()?;

    let mut builder = GraphBuilder::new(DepSource::UvLock, project_root.to_path_buf());
    let mut by_norm_name: HashMap<String, NodeId> = HashMap::new();
    let mut local_pkgs: Vec<(usize, NodeId)> = Vec::new();
    let mut pkg_ids: Vec<Option<NodeId>> = Vec::with_capacity(packages.len());

    for (idx, entry) in packages.iter().enumerate() {
        let Some(table) = entry.as_table() else {
            pkg_ids.push(None);
            continue;
        };
        let Some(name) = table.get("name").and_then(|v| v.as_str()) else {
            pkg_ids.push(None);
            continue;
        };
        let version = table
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let norm = normalize_py_name(name);
        let id = builder.get_or_insert(format!("{norm}@{version}"), name.to_string(), version);
        by_norm_name.insert(norm, id);
        pkg_ids.push(Some(id));

        let is_local = table
            .get("source")
            .and_then(|s| s.as_table())
            .is_some_and(|src| src.contains_key("virtual") || src.contains_key("editable"));
        if is_local {
            local_pkgs.push((idx, id));
        }
    }

    // Wire transitive edges from each package's `dependencies` array.
    for (idx, entry) in packages.iter().enumerate() {
        let Some(parent_id) = pkg_ids[idx] else {
            continue;
        };
        let Some(table) = entry.as_table() else {
            continue;
        };

        if let Some(deps) = table.get("dependencies").and_then(|v| v.as_array()) {
            for dep in deps {
                if let Some(dep_name) = dep.get("name").and_then(|v| v.as_str()) {
                    if let Some(&child_id) = by_norm_name.get(&normalize_py_name(dep_name)) {
                        builder.add_edge(parent_id, child_id);
                    }
                }
            }
        }
    }

    if local_pkgs.len() == 1 {
        let (local_idx, _) = local_pkgs[0];
        if let Some(table) = packages[local_idx].as_table() {
            if let Some(deps) = table.get("dependencies").and_then(|v| v.as_array()) {
                for dep in deps {
                    if let Some(dep_name) = dep.get("name").and_then(|v| v.as_str()) {
                        if let Some(&child_id) = by_norm_name.get(&normalize_py_name(dep_name)) {
                            builder.mark_direct(child_id, false);
                        }
                    }
                }
            }
            if let Some(dev_groups) = table.get("dev-dependencies").and_then(|v| v.as_table()) {
                for group_deps in dev_groups.values() {
                    if let Some(arr) = group_deps.as_array() {
                        for dep in arr {
                            if let Some(dep_name) = dep.get("name").and_then(|v| v.as_str()) {
                                if let Some(&child_id) =
                                    by_norm_name.get(&normalize_py_name(dep_name))
                                {
                                    builder.mark_direct(child_id, true);
                                }
                            }
                        }
                    }
                }
            }
        }
    } else if !local_pkgs.is_empty() {
        for &(_, id) in &local_pkgs {
            builder.mark_workspace_member(id);
        }
    } else {
        for id in pkg_ids.into_iter().flatten() {
            builder.mark_direct(id, false);
        }
    }

    Some(builder.finish())
}

fn parse_poetry_lock(lock_path: &Path, project_root: &Path) -> Option<DepGraph> {
    let content = fs::read_to_string(lock_path).ok()?;
    let value: toml::Value = toml::from_str(&content).ok()?;
    let packages = value.get("package")?.as_array()?;

    let mut builder = GraphBuilder::new(DepSource::PoetryLock, project_root.to_path_buf());
    let mut by_norm_name: HashMap<String, NodeId> = HashMap::new();
    let mut pkg_ids: Vec<Option<NodeId>> = Vec::with_capacity(packages.len());

    for entry in packages {
        let Some(table) = entry.as_table() else {
            pkg_ids.push(None);
            continue;
        };
        let Some(name) = table.get("name").and_then(|v| v.as_str()) else {
            pkg_ids.push(None);
            continue;
        };
        let version = table
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let norm = normalize_py_name(name);
        let id = builder.get_or_insert(format!("{norm}@{version}"), name.to_string(), version);
        by_norm_name.insert(norm, id);
        pkg_ids.push(Some(id));
    }

    for (idx, entry) in packages.iter().enumerate() {
        let Some(parent_id) = pkg_ids[idx] else {
            continue;
        };
        if let Some(deps) = entry.get("dependencies").and_then(|v| v.as_table()) {
            for dep_name in deps.keys() {
                if let Some(&child_id) = by_norm_name.get(&normalize_py_name(dep_name)) {
                    builder.add_edge(parent_id, child_id);
                }
            }
        }
    }

    let (direct_normal, direct_dev) = read_pyproject_direct_names(project_root);
    let mut marked_any = false;
    for name in &direct_normal {
        if let Some(&id) = by_norm_name.get(name) {
            builder.mark_direct(id, false);
            marked_any = true;
        }
    }
    for name in &direct_dev {
        if let Some(&id) = by_norm_name.get(name) {
            builder.mark_direct(id, true);
            marked_any = true;
        }
    }

    if !marked_any {
        for (idx, entry) in packages.iter().enumerate() {
            if let Some(id) = pkg_ids[idx] {
                let is_dev = entry
                    .get("category")
                    .and_then(|v| v.as_str())
                    .is_some_and(|c| c.eq_ignore_ascii_case("dev"));
                builder.mark_direct(id, is_dev);
            }
        }
    }

    Some(builder.finish())
}

fn read_pyproject_direct_names(project_root: &Path) -> (HashSet<String>, HashSet<String>) {
    let mut normal = HashSet::new();
    let mut dev = HashSet::new();
    let Ok(content) = fs::read_to_string(project_root.join("pyproject.toml")) else {
        return (normal, dev);
    };
    let Ok(value) = toml::from_str::<toml::Value>(&content) else {
        return (normal, dev);
    };

    if let Some(deps) = value
        .get("project")
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.as_array())
    {
        for item in deps.iter().filter_map(|v| v.as_str()) {
            let (name, _) = split_pep508_requirement(item);
            if !name.is_empty() {
                normal.insert(normalize_py_name(&name));
            }
        }
    }

    if let Some(poetry) = value.get("tool").and_then(|t| t.get("poetry")) {
        if let Some(deps) = poetry.get("dependencies").and_then(|d| d.as_table()) {
            for name in deps.keys() {
                if !name.eq_ignore_ascii_case("python") {
                    normal.insert(normalize_py_name(name));
                }
            }
        }
        if let Some(dev_deps) = poetry
            .get("group")
            .and_then(|g| g.get("dev"))
            .and_then(|d| d.get("dependencies"))
            .and_then(|d| d.as_table())
        {
            for name in dev_deps.keys() {
                dev.insert(normalize_py_name(name));
            }
        }
    }

    (normal, dev)
}

fn parse_pyproject_fallback(path: &Path, project_root: &Path) -> Option<DepGraph> {
    let content = fs::read_to_string(path).ok()?;
    let value: toml::Value = toml::from_str(&content).ok()?;

    let mut builder = GraphBuilder::new(
        DepSource::ManifestOnly("pyproject.toml"),
        project_root.to_path_buf(),
    );
    builder
        .set_note("No uv.lock or poetry.lock found — showing direct manifest dependencies only.");

    if let Some(deps) = value
        .get("project")
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.as_array())
    {
        for item in deps.iter().filter_map(|v| v.as_str()) {
            let (name, ver) = split_pep508_requirement(item);
            if !name.is_empty() {
                let id = builder.get_or_insert(format!("{name}@{ver}"), name, ver);
                builder.mark_direct(id, false);
            }
        }
    }

    Some(builder.finish())
}

fn parse_requirements_txt(path: &Path, project_root: &Path) -> Option<DepGraph> {
    let content = fs::read_to_string(path).ok()?;
    let mut builder = GraphBuilder::new(
        DepSource::ManifestOnly("requirements.txt"),
        project_root.to_path_buf(),
    );
    builder.set_note("Showing direct entries from requirements.txt (no lockfile tree).");

    for line in content.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() || trimmed.starts_with('-') {
            continue;
        }
        let (name, ver) = split_pep508_requirement(trimmed);
        if !name.is_empty() {
            let id = builder.get_or_insert(format!("{name}@{ver}"), name, ver);
            builder.mark_direct(id, false);
        }
    }

    Some(builder.finish())
}

fn split_pep508_requirement(spec: &str) -> (String, String) {
    let without_marker = spec.split(';').next().unwrap_or(spec).trim();
    let split_idx = without_marker.find(['=', '>', '<', '~', '!', '[', ' ']);
    match split_idx {
        Some(idx) => {
            let name = without_marker[..idx].trim().to_string();
            let rest = without_marker[idx..].trim();
            // Strip extras like `[standard]` before version specifier.
            let ver = if let Some(after_bracket) = rest.strip_prefix('[') {
                after_bracket
                    .split_once(']')
                    .map(|(_, v)| v.trim())
                    .unwrap_or("")
                    .to_string()
            } else {
                rest.to_string()
            };
            (name, ver)
        }
        None => (without_marker.to_string(), String::new()),
    }
}
