use crate::deps::{DepGraph, DepSource, GraphBuilder, NodeId};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Deserialize)]
struct NpmLockFile {
    packages: Option<HashMap<String, NpmV2Package>>,
    dependencies: Option<HashMap<String, NpmV1Package>>,
}

#[derive(Deserialize)]
struct NpmV2Package {
    name: Option<String>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    dependencies: HashMap<String, String>,
    #[serde(rename = "devDependencies", default)]
    dev_dependencies: HashMap<String, String>,
    #[serde(rename = "optionalDependencies", default)]
    optional_dependencies: HashMap<String, String>,
}

#[derive(Deserialize)]
struct NpmV1Package {
    #[serde(default)]
    version: String,
    #[serde(default)]
    dev: bool,
    #[serde(default)]
    requires: HashMap<String, String>,
}

#[derive(Deserialize)]
struct PackageJsonManifest {
    #[serde(default)]
    dependencies: HashMap<String, String>,
    #[serde(rename = "devDependencies", default)]
    dev_dependencies: HashMap<String, String>,
}

/// Parses a Node.js project's `package-lock.json` (v2/v3 and v1) using lean
/// typed serde structs (fast & low-memory even on 10+ MB lockfiles),
/// falling back to `package.json` if no lockfile exists.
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
    let parsed: NpmLockFile = serde_json::from_str(&content).ok()?;

    if let Some(packages) = parsed.packages {
        return Some(parse_lockfile_v2_v3(&packages, project_root));
    }

    if let Some(deps) = parsed.dependencies {
        return Some(parse_lockfile_v1(&deps, project_root));
    }

    None
}

fn parse_lockfile_v2_v3(packages: &HashMap<String, NpmV2Package>, project_root: &Path) -> DepGraph {
    let mut builder = GraphBuilder::with_capacity(
        DepSource::PackageLockJson,
        project_root.to_path_buf(),
        packages.len(),
    );
    let mut key_to_id: HashMap<&str, NodeId> = HashMap::with_capacity(packages.len());

    for (pkg_key, pkg_val) in packages {
        if pkg_key.is_empty() {
            continue;
        }
        let name = extract_npm_pkg_name(pkg_key, pkg_val.name.as_deref());
        let id = builder.get_or_insert(pkg_key.as_str(), name, pkg_val.version.clone());
        key_to_id.insert(pkg_key.as_str(), id);
    }

    if let Some(root_entry) = packages.get("") {
        for dep_name in root_entry
            .dependencies
            .keys()
            .chain(root_entry.optional_dependencies.keys())
        {
            if let Some(child_id) = resolve_hoisted_npm_dep("", dep_name, &key_to_id) {
                builder.mark_direct(child_id, false);
            }
        }
        for dep_name in root_entry.dev_dependencies.keys() {
            if let Some(child_id) = resolve_hoisted_npm_dep("", dep_name, &key_to_id) {
                builder.mark_direct(child_id, true);
            }
        }
    }

    for (pkg_key, pkg_val) in packages {
        if pkg_key.is_empty() {
            continue;
        }
        let Some(&parent_id) = key_to_id.get(pkg_key.as_str()) else {
            continue;
        };

        for dep_name in pkg_val
            .dependencies
            .keys()
            .chain(pkg_val.optional_dependencies.keys())
        {
            if let Some(child_id) = resolve_hoisted_npm_dep(pkg_key, dep_name, &key_to_id) {
                builder.add_edge(parent_id, child_id);
            }
        }
    }

    builder.finish()
}

fn resolve_hoisted_npm_dep(
    from_key: &str,
    dep_name: &str,
    key_to_id: &HashMap<&str, NodeId>,
) -> Option<NodeId> {
    let mut prefix = from_key;
    let mut buf = String::with_capacity(from_key.len() + dep_name.len() + 16);
    loop {
        buf.clear();
        if !prefix.is_empty() {
            buf.push_str(prefix);
            buf.push('/');
        }
        buf.push_str("node_modules/");
        buf.push_str(dep_name);

        if let Some(&id) = key_to_id.get(buf.as_str()) {
            return Some(id);
        }
        if prefix.is_empty() {
            return None;
        }
        prefix = match prefix.rfind("/node_modules/") {
            Some(idx) => &prefix[..idx],
            None => "",
        };
    }
}

fn extract_npm_pkg_name(pkg_key: &str, explicit_name: Option<&str>) -> String {
    if let Some(name) = explicit_name {
        return name.to_string();
    }
    if let Some(pos) = pkg_key.rfind("node_modules/") {
        return pkg_key[pos + "node_modules/".len()..].to_string();
    }
    pkg_key.to_string()
}

fn parse_lockfile_v1(deps: &HashMap<String, NpmV1Package>, project_root: &Path) -> DepGraph {
    let mut builder = GraphBuilder::with_capacity(
        DepSource::PackageLockJson,
        project_root.to_path_buf(),
        deps.len(),
    );
    let mut top_ids: HashMap<&str, NodeId> = HashMap::with_capacity(deps.len());

    for (name, val) in deps {
        let id = builder.get_or_insert(
            format!("{name}@{}", val.version),
            name.clone(),
            val.version.clone(),
        );
        builder.mark_direct(id, val.dev);
        top_ids.insert(name.as_str(), id);
    }

    for (name, val) in deps {
        let Some(&parent_id) = top_ids.get(name.as_str()) else {
            continue;
        };
        for req_name in val.requires.keys() {
            if let Some(&child_id) = top_ids.get(req_name.as_str()) {
                builder.add_edge(parent_id, child_id);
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
    let Ok(manifest) = serde_json::from_str::<PackageJsonManifest>(&content) else {
        return DepGraph::empty(project_root.to_path_buf(), "Unable to parse package.json");
    };

    let mut builder = GraphBuilder::new(
        DepSource::ManifestOnly("package.json"),
        project_root.to_path_buf(),
    );
    builder.set_note("No package-lock.json found — showing direct package.json dependencies only.");

    for (name, ver) in manifest.dependencies {
        let id = builder.get_or_insert(format!("{name}@{ver}"), name, ver);
        builder.mark_direct(id, false);
    }
    for (name, ver) in manifest.dev_dependencies {
        let id = builder.get_or_insert(format!("{name}@{ver}"), name, ver);
        builder.mark_direct(id, true);
    }

    builder.finish()
}
