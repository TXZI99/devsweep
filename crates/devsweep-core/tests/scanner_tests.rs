use devsweep_core::cleaner::{delete_artifact, DeleteMode};
use devsweep_core::rules::Ecosystem;
use devsweep_core::scanner::{
    deduplicate_roots, scan_directory, scan_multi, ScanEvent, ScanOptions,
};
use std::collections::HashSet;
use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::sync::Arc;
use tempfile::tempdir;

#[test]
fn detects_multiple_ecosystems_and_ignores_unrelated_dirs() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();

    // 1. Rust project with target/
    let rust_proj = root.join("my-rust-app");
    fs::create_dir_all(rust_proj.join("target/debug")).expect("mkdir");
    fs::write(rust_proj.join("Cargo.toml"), "[package]\nname = \"a\"").expect("write");
    fs::write(rust_proj.join("target/debug/app.bin"), vec![1u8; 4096]).expect("write");

    // 2. Node project with nested node_modules (must not double count)
    let node_proj = root.join("my-web-app");
    fs::create_dir_all(node_proj.join("node_modules/pkg/node_modules")).expect("mkdir");
    fs::write(node_proj.join("package.json"), "{}").expect("write");
    fs::write(node_proj.join("node_modules/pkg/index.js"), vec![2u8; 2048]).expect("write");

    // 3. Python project with .venv/ and __pycache__/
    let py_proj = root.join("my-py-app");
    fs::create_dir_all(py_proj.join(".venv/lib")).expect("mkdir");
    fs::create_dir_all(py_proj.join("src/__pycache__")).expect("mkdir");
    fs::write(py_proj.join("pyproject.toml"), "[project]").expect("write");
    fs::write(py_proj.join(".venv/lib/site.py"), vec![3u8; 1024]).expect("write");
    fs::write(py_proj.join("src/__pycache__/a.pyc"), vec![4u8; 512]).expect("write");

    // 4. Unrelated folders named "target" and "build" without markers — MUST NOT MATCH
    let safe_dir = root.join("personal-notes");
    fs::create_dir_all(safe_dir.join("target")).expect("mkdir");
    fs::create_dir_all(safe_dir.join("build")).expect("mkdir");
    fs::write(safe_dir.join("target/important.txt"), "keep me!").expect("write");
    fs::write(safe_dir.join("build/photo.jpg"), "keep me too!").expect("write");

    let result = scan_directory(root, &ScanOptions::default(), None);

    assert_eq!(result.artifacts.len(), 4);
    assert!(result.artifacts[0].size_bytes >= result.artifacts[1].size_bytes);
    assert_eq!(result.artifacts[0].ecosystem, Ecosystem::Rust);
    assert_eq!(result.artifacts[0].size_bytes, 4096);
    assert!(result
        .artifacts
        .iter()
        .all(|a| !a.path.starts_with(&safe_dir)));
}

#[test]
fn filters_by_ecosystem_and_min_size() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();

    let rust_proj = root.join("r");
    fs::create_dir_all(rust_proj.join("target")).expect("mkdir");
    fs::write(rust_proj.join("Cargo.toml"), "").expect("write");
    fs::write(rust_proj.join("target/a"), vec![0u8; 1000]).expect("write");

    let node_proj = root.join("n");
    fs::create_dir_all(node_proj.join("node_modules")).expect("mkdir");
    fs::write(node_proj.join("package.json"), "{}").expect("write");
    fs::write(node_proj.join("node_modules/b"), vec![0u8; 5000]).expect("write");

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
fn deduplicates_overlapping_roots_and_streams_events() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();
    let nested = root.join("nested_proj");
    fs::create_dir_all(nested.join("target")).expect("mkdir");
    fs::write(nested.join("Cargo.toml"), "[package]\nname = \"x\"").expect("write");
    fs::write(nested.join("target/out.bin"), vec![1u8; 1024]).expect("write");

    let deduped = deduplicate_roots(&[nested.clone(), root.to_path_buf(), nested.clone()]);
    assert_eq!(deduped.len(), 1);

    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let res = scan_multi(
        &[root.to_path_buf(), nested],
        &ScanOptions::default(),
        None,
        cancel,
        Some(tx),
    );
    assert_eq!(res.artifacts.len(), 1);
    assert!(!res.cancelled);

    let events: Vec<ScanEvent> = rx.try_iter().collect();
    assert!(events
        .iter()
        .any(|e| matches!(e, ScanEvent::ArtifactFound(_))));
    assert!(events.iter().any(|e| matches!(
        e,
        ScanEvent::Finished {
            cancelled: false,
            ..
        }
    )));
}

#[test]
fn respects_cancellation_token_immediately() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();
    let rust_proj = root.join("demo");
    fs::create_dir_all(rust_proj.join("target")).expect("mkdir");
    fs::write(rust_proj.join("Cargo.toml"), "").expect("write");
    fs::write(rust_proj.join("target/a"), vec![0u8; 512]).expect("write");

    let cancel = Arc::new(AtomicBool::new(true));
    let res = scan_multi(
        &[root.to_path_buf()],
        &ScanOptions::default(),
        None,
        cancel,
        None,
    );
    assert!(res.cancelled);
    assert!(res.artifacts.is_empty());
}

#[test]
fn dry_run_preserves_files_and_permanent_deletes() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();

    let rust_proj = root.join("demo");
    let target_dir = rust_proj.join("target");
    fs::create_dir_all(&target_dir).expect("mkdir");
    fs::write(rust_proj.join("Cargo.toml"), "").expect("write");
    fs::write(target_dir.join("out.bin"), vec![9u8; 2048]).expect("write");

    let result = scan_directory(root, &ScanOptions::default(), None);
    assert_eq!(result.artifacts.len(), 1);

    let dry = delete_artifact(&result.artifacts[0], DeleteMode::DryRun);
    assert!(dry.result.is_ok());
    assert_eq!(dry.bytes_freed, 2048);
    assert!(target_dir.exists());

    let perm = delete_artifact(&result.artifacts[0], DeleteMode::Permanent);
    assert!(perm.result.is_ok());
    assert!(!target_dir.exists());
    assert!(rust_proj.join("Cargo.toml").exists());
}
