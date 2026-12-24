use crate::deps::{DepGraph, DepSource, GraphBuilder, NodeId};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Parses a Rust project's `Cargo.lock` (v3/v4) for a full transitive crate graph,
/// falling back to `Cargo.toml` direct dependencies if no lockfile is found.
pub fn parse_rust_deps(project_root: &Path) -> DepGraph {
    if let Some(lock_path) = find_cargo_lock(project_root) {
        if let Some(graph) = parse_cargo_lock(&lock_path, project_root) {
            return graph;
        }
    }
    parse_cargo_toml_fallback(project_root)
}

fn find_cargo_lock(start: &Path) -> Option<PathBuf> {
    let mut current = Some(start);
    for _ in 0..4 {
        let dir = current?;
        let candidate = dir.join("Cargo.lock");
        if candidate.is_file() {
            return Some(candidate);
        }
        current = dir.parent();
    }
    None
}

#[derive(Debug)]
struct RawLockPackage {
    name: String,
    version: String,
    has_source: bool,
    dependencies: Vec<String>,
}

fn parse_cargo_lock(lock_path: &Path, project_root: &Path) -> Option<DepGraph> {
    let content = fs::read_to_string(lock_path).ok()?;
    let value: toml::Value = toml::from_str(&content).ok()?;
    let packages_arr = value.get("package")?.as_array()?;

    let mut raw_pkgs = Vec::with_capacity(packages_arr.len());
    for entry in packages_arr {
        let Some(table) = entry.as_table() else {
            continue;
        };
        let Some(name) = table.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let version = table
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let has_source = table.contains_key("source");
        let dependencies = table
            .get("dependencies")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|d| d.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default();

        raw_pkgs.push(RawLockPackage {
            name: name.to_string(),
            version,
            has_source,
            dependencies,
        });
    }

    if raw_pkgs.is_empty() {
        return None;
    }

    let manifest_info = read_cargo_manifest_info(project_root);
    let mut builder = GraphBuilder::new(DepSource::CargoLock, project_root.to_path_buf());

    // Register all packages and build lookup tables by (name, version) and by name.
    let mut by_name_version: HashMap<(String, String), NodeId> = HashMap::new();
    let mut by_name: HashMap<String, Vec<NodeId>> = HashMap::new();
    let mut local_ids: Vec<(NodeId, String)> = Vec::new();
    let mut raw_ids: Vec<NodeId> = Vec::with_capacity(raw_pkgs.len());

    for pkg in &raw_pkgs {
        let key = format!("{}@{}", pkg.name, pkg.version);
        let id = builder.get_or_insert(key, pkg.name.clone(), pkg.version.clone());
        raw_ids.push(id);
        by_name_version.insert((pkg.name.clone(), pkg.version.clone()), id);
        by_name.entry(pkg.name.clone()).or_default().push(id);
        if !pkg.has_source {
            local_ids.push((id, pkg.name.clone()));
        }
    }

    // Wire all transitive dependency edges.
    for (idx, pkg) in raw_pkgs.iter().enumerate() {
        let parent_id = raw_ids[idx];
        for dep_spec in &pkg.dependencies {
            if let Some(child_id) = resolve_cargo_dep_spec(dep_spec, &by_name_version, &by_name) {
                builder.add_edge(parent_id, child_id);
            }
        }
    }

    // Determine tree roots cleanly:
    // Case A: Single-crate project matching Cargo.toml `[package].name` -> promote its direct deps to roots.
    // Case B: Workspace with multiple local crates -> mark workspace members as root nodes.
    // Case C: Fallback -> any local crates or top-level crates without parents.
    if let Some(ref root_pkg_name) = manifest_info.package_name {
        if let Some(root_idx) = raw_pkgs
            .iter()
            .position(|p| !p.has_source && p.name == *root_pkg_name)
        {
            for dep_spec in &raw_pkgs[root_idx].dependencies {
                if let Some(child_id) = resolve_cargo_dep_spec(dep_spec, &by_name_version, &by_name)
                {
                    let dep_name = parse_cargo_dep_spec(dep_spec).0;
                    let is_dev = manifest_info.dev_deps.contains(dep_name)
                        && !manifest_info.normal_deps.contains(dep_name);
                    builder.mark_direct(child_id, is_dev);
                }
            }
            return Some(builder.finish());
        }
    }

    if local_ids.len() == 1 {
        let root_id = local_ids[0].0;
        if let Some(root_idx) = raw_ids.iter().position(|&id| id == root_id) {
            for dep_spec in &raw_pkgs[root_idx].dependencies {
                if let Some(child_id) = resolve_cargo_dep_spec(dep_spec, &by_name_version, &by_name)
                {
                    builder.mark_direct(child_id, false);
                }
            }
        }
    } else if !local_ids.is_empty() {
        for (id, _) in &local_ids {
            builder.mark_workspace_member(*id);
        }
    } else {
        for &id in &raw_ids {
            builder.mark_direct(id, false);
        }
    }

    Some(builder.finish())
}

fn parse_cargo_dep_spec(spec: &str) -> (&str, Option<&str>) {
    let mut parts = spec.split_whitespace();
    let name = parts.next().unwrap_or(spec);
    let version = parts.next().filter(|tok| {
        !tok.starts_with('(') && tok.chars().next().is_some_and(|c| c.is_ascii_digit())
    });
    (name, version)
}

fn resolve_cargo_dep_spec(
    spec: &str,
    by_name_version: &HashMap<(String, String), NodeId>,
    by_name: &HashMap<String, Vec<NodeId>>,
) -> Option<NodeId> {
    let (name, version) = parse_cargo_dep_spec(spec);
    if let Some(ver) = version {
        if let Some(&id) = by_name_version.get(&(name.to_string(), ver.to_string())) {
            return Some(id);
        }
    }
    by_name.get(name).and_then(|ids| ids.first().copied())
}

#[derive(Default)]
struct CargoManifestInfo {
    package_name: Option<String>,
    normal_deps: HashSet<String>,
    dev_deps: HashSet<String>,
}

fn read_cargo_manifest_info(project_root: &Path) -> CargoManifestInfo {
    let mut info = CargoManifestInfo::default();
    let Ok(content) = fs::read_to_string(project_root.join("Cargo.toml")) else {
        return info;
    };
    let Ok(value) = toml::from_str::<toml::Value>(&content) else {
        return info;
    };

    info.package_name = value
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(ToString::to_string);

    if let Some(deps) = value.get("dependencies").and_then(|d| d.as_table()) {
        for (k, v) in deps {
            let pkg = v
                .get("package")
                .and_then(|p| p.as_str())
                .unwrap_or(k.as_str());
            info.normal_deps.insert(pkg.to_string());
        }
    }

    if let Some(dev_deps) = value.get("dev-dependencies").and_then(|d| d.as_table()) {
        for (k, v) in dev_deps {
            let pkg = v
                .get("package")
                .and_then(|p| p.as_str())
                .unwrap_or(k.as_str());
            info.dev_deps.insert(pkg.to_string());
        }
    }

    info
}

fn parse_cargo_toml_fallback(project_root: &Path) -> DepGraph {
    let manifest_path = project_root.join("Cargo.toml");
    let Ok(content) = fs::read_to_string(&manifest_path) else {
        return DepGraph::empty(
            project_root.to_path_buf(),
            "No Cargo.lock or Cargo.toml found",
        );
    };
    let Ok(value) = toml::from_str::<toml::Value>(&content) else {
        return DepGraph::empty(project_root.to_path_buf(), "Unable to parse Cargo.toml");
    };

    let mut builder = GraphBuilder::new(
        DepSource::ManifestOnly("Cargo.toml"),
        project_root.to_path_buf(),
    );
    builder.set_note("No Cargo.lock found — showing direct manifest dependencies only.");

    for (section, is_dev) in [("dependencies", false), ("dev-dependencies", true)] {
        if let Some(table) = value.get(section).and_then(|v| v.as_table()) {
            for (name, spec) in table {
                let ver = match spec {
                    toml::Value::String(s) => s.clone(),
                    toml::Value::Table(t) => t
                        .get("version")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string)
                        .or_else(|| {
                            t.get("workspace")
                                .and_then(|v| v.as_bool())
                                .filter(|&b| b)
                                .map(|_| "workspace".to_string())
                        })
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                let id = builder.get_or_insert(format!("{name}@{ver}"), name.clone(), ver);
                builder.mark_direct(id, is_dev);
            }
        }
    }

    builder.finish()
}
