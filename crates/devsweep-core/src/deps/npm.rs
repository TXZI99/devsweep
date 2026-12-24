use crate::deps::{DepGraph, DepSource, GraphBuilder, NodeId};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Parses a Node.js project's `package-lock.json` (v2/v3 and v1) for a full
/// transitive dependency graph, falling back to `package.json` if no lockfile exists.
pub fn parse_node_deps(project_root: &Path) -> DepGraph {
    let lock_path = project_root.join("package-lock.json");
    if lock_path.is_file() {
        if let Some(graph) = parse_package_lock(&lock_path, project_root) {
            return graph;
        }
    }
    parse_package_json_fallback(project_root)
}

fn parse_package_lock(lock_path: &Path, project_root: &Path) -> Option<DepGraph> {
    let content = fs::read_to_string(lock_path).ok()?;
    let root_val: Value = serde_json::from_str(&content).ok()?;

    // Lockfile v2 / v3 format (`packages` map)
    if let Some(packages) = root_val.get("packages").and_then(|v| v.as_object()) {
        return Some(parse_lockfile_v2_v3(packages, project_root));
    }

    // Legacy Lockfile v1 format (`dependencies` recursive map)
    if let Some(deps) = root_val.get("dependencies").and_then(|v| v.as_object()) {
        return Some(parse_lockfile_v1(deps, project_root));
    }

    None
}

fn parse_lockfile_v2_v3(
    packages: &serde_json::Map<String, Value>,
    project_root: &Path,
) -> DepGraph {
    let mut builder = GraphBuilder::new(DepSource::PackageLockJson, project_root.to_path_buf());
    let mut key_to_id: HashMap<&str, NodeId> = HashMap::new();

    // Register every non-root package entry keyed by its exact node_modules path.
    for (pkg_key, pkg_val) in packages {
        if pkg_key.is_empty() {
            continue;
        }
        let name = extract_npm_pkg_name(pkg_key, pkg_val);
        let version = pkg_val
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let id = builder.get_or_insert(pkg_key.as_str(), name, version);
        key_to_id.insert(pkg_key.as_str(), id);
    }

    // Wire root direct dependencies from the `""` entry.
    if let Some(root_entry) = packages.get("") {
        for (field, is_dev) in [
            ("dependencies", false),
            ("optionalDependencies", false),
            ("devDependencies", true),
        ] {
            if let Some(dep_map) = root_entry.get(field).and_then(|v| v.as_object()) {
                for dep_name in dep_map.keys() {
                    if let Some(child_id) = resolve_hoisted_npm_dep("", dep_name, &key_to_id) {
                        builder.mark_direct(child_id, is_dev);
                    }
                }
            }
        }
    }

    // Wire all transitive edges using Node's hoisted resolution walk.
    for (pkg_key, pkg_val) in packages {
        if pkg_key.is_empty() {
            continue;
        }
        let Some(&parent_id) = key_to_id.get(pkg_key.as_str()) else {
            continue;
        };

        for field in ["dependencies", "optionalDependencies"] {
            if let Some(dep_map) = pkg_val.get(field).and_then(|v| v.as_object()) {
                for dep_name in dep_map.keys() {
                    if let Some(child_id) = resolve_hoisted_npm_dep(pkg_key, dep_name, &key_to_id) {
                        builder.add_edge(parent_id, child_id);
                    }
                }
            }
        }
    }

    builder.finish()
}

/// Resolves `dep_name` required from `from_key` by walking up `node_modules` ancestors.
fn resolve_hoisted_npm_dep(
    from_key: &str,
    dep_name: &str,
    key_to_id: &HashMap<&str, NodeId>,
) -> Option<NodeId> {
    let mut prefix = from_key;
    loop {
        let candidate = if prefix.is_empty() {
            format!("node_modules/{dep_name}")
        } else {
            format!("{prefix}/node_modules/{dep_name}")
        };
        if let Some(&id) = key_to_id.get(candidate.as_str()) {
            return Some(id);
        }
        if prefix.is_empty() {
            return None;
        }
        // Step up to the enclosing node_modules parent (if any).
        prefix = match prefix.rfind("/node_modules/") {
            Some(idx) => &prefix[..idx],
            None => "",
        };
    }
}

fn extract_npm_pkg_name(pkg_key: &str, pkg_val: &Value) -> String {
    if let Some(name) = pkg_val.get("name").and_then(|v| v.as_str()) {
        return name.to_string();
    }
    if let Some(pos) = pkg_key.rfind("node_modules/") {
        return pkg_key[pos + "node_modules/".len()..].to_string();
    }
    pkg_key.to_string()
}

fn parse_lockfile_v1(deps: &serde_json::Map<String, Value>, project_root: &Path) -> DepGraph {
    let mut builder = GraphBuilder::new(DepSource::PackageLockJson, project_root.to_path_buf());
    let mut top_ids: HashMap<String, NodeId> = HashMap::new();

    for (name, val) in deps {
        let ver = val
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let is_dev = val.get("dev").and_then(|v| v.as_bool()).unwrap_or(false);
        let id = builder.get_or_insert(format!("{name}@{ver}"), name.clone(), ver);
        builder.mark_direct(id, is_dev);
        top_ids.insert(name.clone(), id);
    }

    for (name, val) in deps {
        let Some(&parent_id) = top_ids.get(name) else {
            continue;
        };
        if let Some(requires) = val.get("requires").and_then(|v| v.as_object()) {
            for req_name in requires.keys() {
                if let Some(&child_id) = top_ids.get(req_name) {
                    builder.add_edge(parent_id, child_id);
                }
            }
        }
    }

    builder.finish()
}

fn parse_package_json_fallback(project_root: &Path) -> DepGraph {
    let path = project_root.join("package.json");
    let Ok(content) = fs::read_to_string(&path) else {
        return DepGraph::empty(
            project_root.to_path_buf(),
            "No package-lock.json or package.json found",
        );
    };
    let Ok(val) = serde_json::from_str::<Value>(&content) else {
        return DepGraph::empty(project_root.to_path_buf(), "Unable to parse package.json");
    };

    let mut builder = GraphBuilder::new(
        DepSource::ManifestOnly("package.json"),
        project_root.to_path_buf(),
    );
    builder.set_note("No package-lock.json found — showing direct package.json dependencies only.");

    for (section, is_dev) in [("dependencies", false), ("devDependencies", true)] {
        if let Some(map) = val.get(section).and_then(|v| v.as_object()) {
            for (name, ver_val) in map {
                let ver = ver_val.as_str().unwrap_or("").to_string();
                let id = builder.get_or_insert(format!("{name}@{ver}"), name.clone(), ver);
                builder.mark_direct(id, is_dev);
            }
        }
    }

    builder.finish()
}
