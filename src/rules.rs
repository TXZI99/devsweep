use serde::Serialize;
use std::fmt;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// Supported developer ecosystems.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ecosystem {
    Rust,
    Node,
    Python,
    Java,
    DotNet,
    Cpp,
    Flutter,
    Zig,
    Elixir,
    Swift,
    Terraform,
}

impl Ecosystem {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Node => "Node",
            Self::Python => "Python",
            Self::Java => "Java",
            Self::DotNet => ".NET",
            Self::Cpp => "C/C++",
            Self::Flutter => "Flutter",
            Self::Zig => "Zig",
            Self::Elixir => "Elixir",
            Self::Swift => "Swift",
            Self::Terraform => "Terraform",
        }
    }

    pub fn from_filter(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "rust" | "cargo" => Some(Self::Rust),
            "node" | "nodejs" | "js" | "ts" | "javascript" | "typescript" => Some(Self::Node),
            "python" | "py" => Some(Self::Python),
            "java" | "kotlin" | "gradle" | "maven" => Some(Self::Java),
            "dotnet" | ".net" | "csharp" | "cs" => Some(Self::DotNet),
            "cpp" | "c++" | "c" | "cmake" => Some(Self::Cpp),
            "flutter" | "dart" => Some(Self::Flutter),
            "zig" => Some(Self::Zig),
            "elixir" | "mix" => Some(Self::Elixir),
            "swift" => Some(Self::Swift),
            "terraform" | "tf" => Some(Self::Terraform),
            _ => None,
        }
    }
}

impl fmt::Display for Ecosystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// How to verify that a candidate artifact folder actually belongs to a project.
#[derive(Debug, Clone, Copy)]
pub enum ParentMarker {
    /// Any of the exact filenames exists in the parent directory.
    ExactFile(&'static [&'static str]),
    /// Any file with one of these extensions exists in the parent directory.
    Extension(&'static [&'static str]),
    /// Safe to match without a parent marker (e.g. `__pycache__`, `.pytest_cache`).
    Unconditional,
}

#[derive(Debug, Clone, Copy)]
pub struct ArtifactRule {
    pub dir_name: &'static str,
    pub ecosystem: Ecosystem,
    pub marker: ParentMarker,
}

/// Built-in safe artifact detection rules.
/// Every potentially ambiguous directory name (`target`, `build`, `bin`, `obj`)
/// requires a verified project marker file in the parent directory.
pub const RULES: &[ArtifactRule] = &[
    // Rust
    ArtifactRule {
        dir_name: "target",
        ecosystem: Ecosystem::Rust,
        marker: ParentMarker::ExactFile(&["Cargo.toml"]),
    },
    // Node.js / JS / TS
    ArtifactRule {
        dir_name: "node_modules",
        ecosystem: Ecosystem::Node,
        marker: ParentMarker::ExactFile(&["package.json"]),
    },
    ArtifactRule {
        dir_name: ".next",
        ecosystem: Ecosystem::Node,
        marker: ParentMarker::ExactFile(&["package.json"]),
    },
    ArtifactRule {
        dir_name: ".nuxt",
        ecosystem: Ecosystem::Node,
        marker: ParentMarker::ExactFile(&["package.json"]),
    },
    ArtifactRule {
        dir_name: ".svelte-kit",
        ecosystem: Ecosystem::Node,
        marker: ParentMarker::ExactFile(&["package.json"]),
    },
    ArtifactRule {
        dir_name: ".turbo",
        ecosystem: Ecosystem::Node,
        marker: ParentMarker::ExactFile(&["package.json", "turbo.json"]),
    },
    ArtifactRule {
        dir_name: ".parcel-cache",
        ecosystem: Ecosystem::Node,
        marker: ParentMarker::ExactFile(&["package.json"]),
    },
    ArtifactRule {
        dir_name: ".angular",
        ecosystem: Ecosystem::Node,
        marker: ParentMarker::ExactFile(&["angular.json", "package.json"]),
    },
    // Python
    ArtifactRule {
        dir_name: ".venv",
        ecosystem: Ecosystem::Python,
        marker: ParentMarker::ExactFile(&[
            "pyproject.toml",
            "requirements.txt",
            "setup.py",
            "setup.cfg",
            "Pipfile",
            "poetry.lock",
        ]),
    },
    ArtifactRule {
        dir_name: "venv",
        ecosystem: Ecosystem::Python,
        marker: ParentMarker::ExactFile(&[
            "pyproject.toml",
            "requirements.txt",
            "setup.py",
            "setup.cfg",
            "Pipfile",
        ]),
    },
    ArtifactRule {
        dir_name: "__pycache__",
        ecosystem: Ecosystem::Python,
        marker: ParentMarker::Unconditional,
    },
    ArtifactRule {
        dir_name: ".pytest_cache",
        ecosystem: Ecosystem::Python,
        marker: ParentMarker::Unconditional,
    },
    ArtifactRule {
        dir_name: ".mypy_cache",
        ecosystem: Ecosystem::Python,
        marker: ParentMarker::Unconditional,
    },
    ArtifactRule {
        dir_name: ".ruff_cache",
        ecosystem: Ecosystem::Python,
        marker: ParentMarker::Unconditional,
    },
    ArtifactRule {
        dir_name: ".tox",
        ecosystem: Ecosystem::Python,
        marker: ParentMarker::ExactFile(&["tox.ini", "pyproject.toml", "setup.py"]),
    },
    // Java / Kotlin
    ArtifactRule {
        dir_name: ".gradle",
        ecosystem: Ecosystem::Java,
        marker: ParentMarker::ExactFile(&[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ]),
    },
    ArtifactRule {
        dir_name: "build",
        ecosystem: Ecosystem::Java,
        marker: ParentMarker::ExactFile(&["build.gradle", "build.gradle.kts"]),
    },
    ArtifactRule {
        dir_name: "target",
        ecosystem: Ecosystem::Java,
        marker: ParentMarker::ExactFile(&["pom.xml"]),
    },
    // .NET / C# / F#
    ArtifactRule {
        dir_name: "bin",
        ecosystem: Ecosystem::DotNet,
        marker: ParentMarker::Extension(&["csproj", "fsproj", "vbproj"]),
    },
    ArtifactRule {
        dir_name: "obj",
        ecosystem: Ecosystem::DotNet,
        marker: ParentMarker::Extension(&["csproj", "fsproj", "vbproj"]),
    },
    // C / C++
    ArtifactRule {
        dir_name: "cmake-build-debug",
        ecosystem: Ecosystem::Cpp,
        marker: ParentMarker::ExactFile(&["CMakeLists.txt"]),
    },
    ArtifactRule {
        dir_name: "cmake-build-release",
        ecosystem: Ecosystem::Cpp,
        marker: ParentMarker::ExactFile(&["CMakeLists.txt"]),
    },
    ArtifactRule {
        dir_name: "build",
        ecosystem: Ecosystem::Cpp,
        marker: ParentMarker::ExactFile(&["CMakeLists.txt"]),
    },
    // Flutter / Dart
    ArtifactRule {
        dir_name: ".dart_tool",
        ecosystem: Ecosystem::Flutter,
        marker: ParentMarker::ExactFile(&["pubspec.yaml"]),
    },
    ArtifactRule {
        dir_name: "build",
        ecosystem: Ecosystem::Flutter,
        marker: ParentMarker::ExactFile(&["pubspec.yaml"]),
    },
    // Zig
    ArtifactRule {
        dir_name: "zig-out",
        ecosystem: Ecosystem::Zig,
        marker: ParentMarker::ExactFile(&["build.zig"]),
    },
    ArtifactRule {
        dir_name: ".zig-cache",
        ecosystem: Ecosystem::Zig,
        marker: ParentMarker::ExactFile(&["build.zig"]),
    },
    ArtifactRule {
        dir_name: "zig-cache",
        ecosystem: Ecosystem::Zig,
        marker: ParentMarker::ExactFile(&["build.zig"]),
    },
    // Elixir
    ArtifactRule {
        dir_name: "_build",
        ecosystem: Ecosystem::Elixir,
        marker: ParentMarker::ExactFile(&["mix.exs"]),
    },
    ArtifactRule {
        dir_name: "deps",
        ecosystem: Ecosystem::Elixir,
        marker: ParentMarker::ExactFile(&["mix.exs"]),
    },
    // Swift
    ArtifactRule {
        dir_name: ".build",
        ecosystem: Ecosystem::Swift,
        marker: ParentMarker::ExactFile(&["Package.swift"]),
    },
    // Terraform
    ArtifactRule {
        dir_name: ".terraform",
        ecosystem: Ecosystem::Terraform,
        marker: ParentMarker::Extension(&["tf"]),
    },
];

/// Directories we should never descend into while scanning.
pub fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".hg"
            | ".svn"
            | "$RECYCLE.BIN"
            | "System Volume Information"
            | "Windows"
            | "ProgramData"
            | ".Trash"
    )
}

/// Checks if `dir_name` inside `parent_dir` matches any artifact rule.
pub fn match_artifact(dir_name: &str, parent_dir: &Path) -> Option<Ecosystem> {
    for rule in RULES {
        if rule.dir_name != dir_name {
            continue;
        }
        if parent_has_marker(parent_dir, rule.marker) {
            return Some(rule.ecosystem);
        }
    }
    None
}

fn parent_has_marker(parent_dir: &Path, marker: ParentMarker) -> bool {
    match marker {
        ParentMarker::Unconditional => true,
        ParentMarker::ExactFile(files) => files.iter().any(|f| parent_dir.join(f).is_file()),
        ParentMarker::Extension(exts) => {
            let Ok(entries) = std::fs::read_dir(parent_dir) else {
                return false;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    if exts.iter().any(|wanted| ext.eq_ignore_ascii_case(wanted)) {
                        return true;
                    }
                }
            }
            false
        }
    }
}

/// Human-readable binary byte size (e.g., `1.42 GB`, `318.4 MB`).
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Parses human-friendly size strings like `50MB`, `1.5GB`, `500KB`, or raw bytes.
pub fn parse_size(input: &str) -> Result<u64, String> {
    let s = input.trim().to_ascii_uppercase();
    if s.is_empty() {
        return Err("empty size".into());
    }

    let (num_str, mult): (&str, f64) = if let Some(n) = s.strip_suffix("TB") {
        (n, 1024.0 * 1024.0 * 1024.0 * 1024.0)
    } else if let Some(n) = s.strip_suffix("GB") {
        (n, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(n) = s.strip_suffix("MB") {
        (n, 1024.0 * 1024.0)
    } else if let Some(n) = s.strip_suffix("KB") {
        (n, 1024.0)
    } else if let Some(n) = s.strip_suffix('G') {
        (n, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(n) = s.strip_suffix('M') {
        (n, 1024.0 * 1024.0)
    } else if let Some(n) = s.strip_suffix('K') {
        (n, 1024.0)
    } else if let Some(n) = s.strip_suffix('B') {
        (n, 1.0)
    } else {
        (s.as_str(), 1.0)
    };

    let val: f64 = num_str
        .trim()
        .parse()
        .map_err(|_| format!("invalid size value: '{input}'"))?;
    if val < 0.0 || !val.is_finite() {
        return Err(format!("size must be non-negative: '{input}'"));
    }
    Ok((val * mult) as u64)
}

/// Human-readable relative age from a `SystemTime` (e.g., `today`, `5d ago`, `3mo ago`).
pub fn format_age(modified: SystemTime) -> String {
    let elapsed = SystemTime::now()
        .duration_since(modified)
        .unwrap_or(Duration::ZERO);
    let secs = elapsed.as_secs();
    let days = secs / 86_400;

    if days == 0 {
        let hours = secs / 3600;
        if hours == 0 {
            "just now".to_string()
        } else {
            format!("{hours}h ago")
        }
    } else if days < 30 {
        format!("{days}d ago")
    } else if days < 365 {
        format!("{}mo ago", days / 30)
    } else {
        format!("{}y ago", days / 365)
    }
}

/// Returns age in whole days.
pub fn age_in_days(modified: SystemTime) -> u64 {
    SystemTime::now()
        .duration_since(modified)
        .unwrap_or(Duration::ZERO)
        .as_secs()
        / 86_400
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(10 * 1024 * 1024), "10.0 MB");
        assert_eq!(format_size(2 * 1024 * 1024 * 1024), "2.00 GB");
    }

    #[test]
    fn test_parse_size() {
        assert_eq!(parse_size("500").unwrap(), 500);
        assert_eq!(parse_size("10KB").unwrap(), 10 * 1024);
        assert_eq!(parse_size("50mb").unwrap(), 50 * 1024 * 1024);
        assert_eq!(
            parse_size("1.5GB").unwrap(),
            (1.5 * 1024.0 * 1024.0 * 1024.0) as u64
        );
        assert!(parse_size("abc").is_err());
    }
}
