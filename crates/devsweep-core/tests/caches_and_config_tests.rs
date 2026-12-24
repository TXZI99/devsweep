use devsweep_core::caches::discover_global_caches_with;
use devsweep_core::cleaner::DeleteMode;
use devsweep_core::config::{AppConfig, ScanRootConfig};
use devsweep_core::rules::Ecosystem;
use std::fs;
use std::path::PathBuf;
use tempfile::tempdir;

#[test]
fn discovers_existing_global_caches_with_env_overrides() {
    let dir = tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let cache = dir.path().join("cache");
    let local = dir.path().join("local");
    let custom_cargo = dir.path().join("custom_cargo");

    fs::create_dir_all(custom_cargo.join("registry/cache")).expect("mkdir");
    fs::create_dir_all(cache.join("uv")).expect("mkdir");
    fs::create_dir_all(home.join(".nuget/packages")).expect("mkdir");

    let found = discover_global_caches_with(home, cache, local, |key| match key {
        "CARGO_HOME" => Some(custom_cargo.clone()),
        _ => None,
    });

    assert_eq!(found.len(), 3);
    assert!(found.iter().any(|c| c.ecosystem == Ecosystem::Rust));
    assert!(found.iter().any(|c| c.ecosystem == Ecosystem::Python));
    assert!(found.iter().any(|c| c.ecosystem == Ecosystem::DotNet));
}

#[test]
fn config_toml_roundtrip() {
    let dir = tempdir().expect("tempdir");
    let cfg_path = dir.path().join("config.toml");

    let original = AppConfig {
        scan_roots: vec![
            ScanRootConfig {
                path: PathBuf::from("/tmp/projects"),
                enabled: true,
            },
            ScanRootConfig {
                path: PathBuf::from("/tmp/archive"),
                enabled: false,
            },
        ],
        include_global_caches: true,
        default_delete_mode: DeleteMode::Trash,
        min_size_bytes: 50 * 1024 * 1024,
        stale_only_30d: true,
    };

    original.save_to(&cfg_path).expect("save config");
    let loaded = AppConfig::load_from(&cfg_path).expect("load config");
    assert_eq!(original, loaded);
}
