use crate::deps::{DepGraph, DepSource, GraphBuilder};
use crate::rules::Ecosystem;
use std::fs;
use std::path::Path;

/// Lightweight, deterministic manifest-only dependency readers for ecosystems
/// without a dedicated transitive lockfile parser.
pub fn parse_manifest_fallback(project_root: &Path, ecosystem: Ecosystem) -> DepGraph {
    match ecosystem {
        Ecosystem::DotNet => parse_csproj(project_root),
        Ecosystem::Go => parse_go_mod(project_root),
        Ecosystem::Flutter => parse_pubspec(project_root),
        other => DepGraph::empty(
            project_root.to_path_buf(),
            format!(
                "Transitive lockfile graph is not yet implemented for {}.",
                other.label()
            ),
        ),
    }
}

fn parse_csproj(project_root: &Path) -> DepGraph {
    let Ok(entries) = fs::read_dir(project_root) else {
        return DepGraph::empty(project_root.to_path_buf(), "Cannot read project directory");
    };

    let csproj = entries.flatten().find(|e| {
        e.path()
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ext.eq_ignore_ascii_case("csproj") || ext.eq_ignore_ascii_case("fsproj")
            })
    });

    let Some(entry) = csproj else {
        return DepGraph::empty(project_root.to_path_buf(), "No .csproj/.fsproj file found");
    };

    let Ok(content) = fs::read_to_string(entry.path()) else {
        return DepGraph::empty(project_root.to_path_buf(), "Unable to read project file");
    };

    let mut builder = GraphBuilder::new(
        DepSource::ManifestOnly("*.csproj"),
        project_root.to_path_buf(),
    );
    builder.set_note("Direct PackageReference items from .NET project manifest.");

    for line in content.lines() {
        if !line.contains("<PackageReference") {
            continue;
        }
        if let Some(name) = extract_xml_attr(line, "Include") {
            let ver = extract_xml_attr(line, "Version").unwrap_or_default();
            let id = builder.get_or_insert(format!("{name}@{ver}"), name, ver);
            builder.mark_direct(id, false);
        }
    }

    builder.finish()
}

fn extract_xml_attr(line: &str, attr: &str) -> Option<String> {
    let pattern = format!("{attr}=\"");
    let start = line.find(&pattern)? + pattern.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn parse_go_mod(project_root: &Path) -> DepGraph {
    let Ok(content) = fs::read_to_string(project_root.join("go.mod")) else {
        return DepGraph::empty(project_root.to_path_buf(), "No go.mod found");
    };

    let mut builder = GraphBuilder::new(
        DepSource::ManifestOnly("go.mod"),
        project_root.to_path_buf(),
    );
    builder.set_note("Direct module requirements from go.mod.");

    let mut in_require_block = false;
    for raw_line in content.lines() {
        let line = raw_line.split("//").next().unwrap_or("").trim();
        if line.starts_with("require (") || line == "require(" {
            in_require_block = true;
            continue;
        }
        if in_require_block && line == ")" {
            in_require_block = false;
            continue;
        }

        let candidate = if in_require_block {
            Some(line)
        } else {
            line.strip_prefix("require ")
        };

        if let Some(req) = candidate {
            let mut parts = req.split_whitespace();
            if let (Some(name), Some(ver)) = (parts.next(), parts.next()) {
                let is_indirect = raw_line.contains("// indirect");
                let id = builder.get_or_insert(
                    format!("{name}@{ver}"),
                    name.to_string(),
                    ver.to_string(),
                );
                builder.mark_direct(id, is_indirect);
            }
        }
    }

    builder.finish()
}

fn parse_pubspec(project_root: &Path) -> DepGraph {
    let Ok(content) = fs::read_to_string(project_root.join("pubspec.yaml")) else {
        return DepGraph::empty(project_root.to_path_buf(), "No pubspec.yaml found");
    };

    let mut builder = GraphBuilder::new(
        DepSource::ManifestOnly("pubspec.yaml"),
        project_root.to_path_buf(),
    );
    builder.set_note("Direct packages from pubspec.yaml.");

    let mut section: Option<bool> = None; // Some(false) = dependencies, Some(true) = dev_dependencies
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !raw_line.starts_with(' ') && !raw_line.starts_with('\t') {
            section = match trimmed {
                "dependencies:" => Some(false),
                "dev_dependencies:" => Some(true),
                _ => None,
            };
            continue;
        }
        if let Some(is_dev) = section {
            // Only pick 2-space indented top-level dependency keys.
            if raw_line.starts_with("  ") && !raw_line.starts_with("   ") {
                if let Some((name, rest)) = trimmed.split_once(':') {
                    let ver = rest.trim().to_string();
                    let id = builder.get_or_insert(
                        format!("{name}@{ver}"),
                        name.trim().to_string(),
                        ver,
                    );
                    builder.mark_direct(id, is_dev);
                }
            }
        }
    }

    builder.finish()
}
