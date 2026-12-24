use devsweep::cleaner::{delete_artifact, DeleteMode};
use devsweep::rules::Ecosystem;
use devsweep::scanner::{scan_directory, ScanOptions};
use std::collections::HashSet;
use std::fs;
use tempfile::tempdir;

#[test]
fn detects_multiple_ecosystems_and_ignores_unrelated_dirs() {
    let dir = tempdir().unwrap();
    let root = dir.path();

    // 1. Rust project with target/
    let rust_proj = root.join("my-rust-app");
    fs::create_dir_all(rust_proj.join("target/debug")).unwrap();
    fs::write(rust_proj.join("Cargo.toml"), "[package]\nname = \"a\"").unwrap();
    fs::write(rust_proj.join("target/debug/app.bin"), vec![1u8; 4096]).unwrap();

    // 2. Node project with node_modules/ (and nested node_modules that must not be double-counted)
    let node_proj = root.join("my-web-app");
    fs::create_dir_all(node_proj.join("node_modules/pkg/node_modules")).unwrap();
    fs::write(node_proj.join("package.json"), "{}").unwrap();
    fs::write(node_proj.join("node_modules/pkg/index.js"), vec![2u8; 2048]).unwrap();

    // 3. Python project with .venv/ and __pycache__/
    let py_proj = root.join("my-py-app");
    fs::create_dir_all(py_proj.join(".venv/lib")).unwrap();
    fs::create_dir_all(py_proj.join("src/__pycache__")).unwrap();
    fs::write(py_proj.join("pyproject.toml"), "[project]").unwrap();
    fs::write(py_proj.join(".venv/lib/site.py"), vec![3u8; 1024]).unwrap();
    fs::write(py_proj.join("src/__pycache__/a.pyc"), vec![4u8; 512]).unwrap();

    // 4. Unrelated folder named "target" and "build" WITHOUT marker files — MUST NOT MATCH
    let safe_dir = root.join("personal-notes");
    fs::create_dir_all(safe_dir.join("target")).unwrap();
    fs::create_dir_all(safe_dir.join("build")).unwrap();
    fs::write(safe_dir.join("target/important.txt"), "keep me!").unwrap();
    fs::write(safe_dir.join("build/photo.jpg"), "keep me too!").unwrap();

    let result = scan_directory(root, &ScanOptions::default(), None);

    // Should find: rust target, node_modules, .venv, __pycache__ (4 items total)
    assert_eq!(result.artifacts.len(), 4);

    // Sorted descending by size
    assert!(result.artifacts[0].size_bytes >= result.artifacts[1].size_bytes);
    assert_eq!(result.artifacts[0].ecosystem, Ecosystem::Rust);
    assert_eq!(result.artifacts[0].size_bytes, 4096);

    // Ensure personal-notes/target and build were NOT matched
    assert!(result
        .artifacts
        .iter()
        .all(|a| !a.path.starts_with(&safe_dir)));
}

#[test]
fn filters_by_ecosystem_and_min_size() {
    let dir = tempdir().unwrap();
    let root = dir.path();

    let rust_proj = root.join("r");
    fs::create_dir_all(rust_proj.join("target")).unwrap();
    fs::write(rust_proj.join("Cargo.toml"), "").unwrap();
    fs::write(rust_proj.join("target/a"), vec![0u8; 1000]).unwrap();

    let node_proj = root.join("n");
    fs::create_dir_all(node_proj.join("node_modules")).unwrap();
    fs::write(node_proj.join("package.json"), "{}").unwrap();
    fs::write(node_proj.join("node_modules/b"), vec![0u8; 5000]).unwrap();

    let mut ecos = HashSet::new();
    ecos.insert(Ecosystem::Node);

    let options = ScanOptions {
        min_size_bytes: 2000,
        ecosystems: Some(ecos),
        ..Default::default()
    };

    let result = scan_directory(root, &options, None);
    assert_eq!(result.artifacts.len(), 1);
    assert_eq!(result.artifacts[0].ecosystem, Ecosystem::Node);
}

#[test]
fn dry_run_preserves_files_and_permanent_deletes() {
    let dir = tempdir().unwrap();
    let root = dir.path();

    let rust_proj = root.join("demo");
    let target_dir = rust_proj.join("target");
    fs::create_dir_all(&target_dir).unwrap();
    fs::write(rust_proj.join("Cargo.toml"), "").unwrap();
    fs::write(target_dir.join("out.bin"), vec![9u8; 2048]).unwrap();

    let result = scan_directory(root, &ScanOptions::default(), None);
    assert_eq!(result.artifacts.len(), 1);

    // Dry run should NOT delete
    let dry = delete_artifact(&result.artifacts[0], DeleteMode::DryRun);
    assert!(dry.result.is_ok());
    assert_eq!(dry.bytes_freed, 2048);
    assert!(target_dir.exists());

    // Permanent delete should remove target/ but keep Cargo.toml
    let perm = delete_artifact(&result.artifacts[0], DeleteMode::Permanent);
    assert!(perm.result.is_ok());
    assert!(!target_dir.exists());
    assert!(rust_proj.join("Cargo.toml").exists());
}
