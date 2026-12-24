use crate::rules::Ecosystem;
use directories::BaseDirs;
use std::collections::HashSet;
use std::env;
use std::path::PathBuf;

/// A candidate global developer cache directory on the host OS.
#[derive(Debug, Clone)]
pub struct GlobalCacheCandidate {
    pub label: String,
    pub ecosystem: Ecosystem,
    pub path: PathBuf,
}

/// Discovers existing, deduplicated global developer cache directories across
/// Rust, Node.js, Python, Java, .NET, and Go, honoring standard environment variable overrides.
pub fn discover_global_caches() -> Vec<GlobalCacheCandidate> {
    let Some(base) = BaseDirs::new() else {
        return Vec::new();
    };
    discover_global_caches_with(
        base.home_dir().to_path_buf(),
        base.cache_dir().to_path_buf(),
        base.data_local_dir().to_path_buf(),
        |key| env::var_os(key).map(PathBuf::from),
    )
}

/// Testable core resolver accepting explicit base dirs and env lookup function.
pub fn discover_global_caches_with<F>(
    home: PathBuf,
    cache_dir: PathBuf,
    data_local: PathBuf,
    get_env: F,
) -> Vec<GlobalCacheCandidate>
where
    F: Fn(&str) -> Option<PathBuf>,
{
    let mut raw = Vec::new();

    // Rust (Cargo)
    let cargo_home = get_env("CARGO_HOME").unwrap_or_else(|| home.join(".cargo"));
    raw.push(GlobalCacheCandidate {
        label: "Cargo Registry Cache".into(),
        ecosystem: Ecosystem::Rust,
        path: cargo_home.join("registry").join("cache"),
    });
    raw.push(GlobalCacheCandidate {
        label: "Cargo Registry Sources".into(),
        ecosystem: Ecosystem::Rust,
        path: cargo_home.join("registry").join("src"),
    });
    raw.push(GlobalCacheCandidate {
        label: "Cargo Git Checkouts".into(),
        ecosystem: Ecosystem::Rust,
        path: cargo_home.join("git").join("checkouts"),
    });

    // Node.js (npm, pnpm, yarn)
    if let Some(npm_env) = get_env("NPM_CONFIG_CACHE").or_else(|| get_env("npm_config_cache")) {
        raw.push(GlobalCacheCandidate {
            label: "npm Cache".into(),
            ecosystem: Ecosystem::Node,
            path: npm_env,
        });
    } else {
        raw.push(GlobalCacheCandidate {
            label: "npm Cache".into(),
            ecosystem: Ecosystem::Node,
            path: data_local.join("npm-cache"),
        });
        raw.push(GlobalCacheCandidate {
            label: "npm Cache (~/.npm)".into(),
            ecosystem: Ecosystem::Node,
            path: home.join(".npm"),
        });
    }

    if let Some(pnpm_store) = get_env("PNPM_HOME") {
        raw.push(GlobalCacheCandidate {
            label: "pnpm Store".into(),
            ecosystem: Ecosystem::Node,
            path: pnpm_store.join("store"),
        });
    }
    raw.push(GlobalCacheCandidate {
        label: "pnpm Store".into(),
        ecosystem: Ecosystem::Node,
        path: data_local.join("pnpm").join("store"),
    });
    raw.push(GlobalCacheCandidate {
        label: "Yarn Cache".into(),
        ecosystem: Ecosystem::Node,
        path: cache_dir.join("Yarn"),
    });
    raw.push(GlobalCacheCandidate {
        label: "Yarn Cache".into(),
        ecosystem: Ecosystem::Node,
        path: cache_dir.join("yarn"),
    });

    // Python (pip, uv)
    let pip_cache = get_env("PIP_CACHE_DIR").unwrap_or_else(|| cache_dir.join("pip"));
    raw.push(GlobalCacheCandidate {
        label: "pip Cache".into(),
        ecosystem: Ecosystem::Python,
        path: pip_cache,
    });
    let uv_cache = get_env("UV_CACHE_DIR").unwrap_or_else(|| cache_dir.join("uv"));
    raw.push(GlobalCacheCandidate {
        label: "uv Cache".into(),
        ecosystem: Ecosystem::Python,
        path: uv_cache,
    });

    // Java / Kotlin (Gradle, Maven)
    let gradle_home = get_env("GRADLE_USER_HOME").unwrap_or_else(|| home.join(".gradle"));
    raw.push(GlobalCacheCandidate {
        label: "Gradle Caches".into(),
        ecosystem: Ecosystem::Java,
        path: gradle_home.join("caches"),
    });
    raw.push(GlobalCacheCandidate {
        label: "Maven Repository".into(),
        ecosystem: Ecosystem::Java,
        path: home.join(".m2").join("repository"),
    });

    // .NET (NuGet)
    let nuget_pkgs =
        get_env("NUGET_PACKAGES").unwrap_or_else(|| home.join(".nuget").join("packages"));
    raw.push(GlobalCacheCandidate {
        label: "NuGet Packages Cache".into(),
        ecosystem: Ecosystem::DotNet,
        path: nuget_pkgs,
    });

    // Go (Module cache)
    let go_mod_cache = get_env("GOMODCACHE").unwrap_or_else(|| {
        get_env("GOPATH")
            .unwrap_or_else(|| home.join("go"))
            .join("pkg")
            .join("mod")
            .join("cache")
    });
    raw.push(GlobalCacheCandidate {
        label: "Go Module Cache".into(),
        ecosystem: Ecosystem::Go,
        path: go_mod_cache,
    });

    // Filter to existing directories and deduplicate canonical paths.
    let mut seen = HashSet::new();
    let mut existing = Vec::new();
    for candidate in raw {
        if !candidate.path.is_dir() {
            continue;
        }
        let key = candidate
            .path
            .canonicalize()
            .unwrap_or_else(|_| candidate.path.clone());
        if seen.insert(key) {
            existing.push(candidate);
        }
    }

    existing
}
