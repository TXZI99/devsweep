use devsweep_core::fs_tree::inspect_dir_tree;
use std::fs;
use std::sync::atomic::AtomicBool;
use tempfile::tempdir;

#[test]
fn builds_accurate_size_sorted_dir_tree_and_largest_files() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();

    fs::create_dir_all(root.join("debug/deps")).expect("mkdir");
    fs::create_dir_all(root.join("release")).expect("mkdir");
    fs::write(root.join("debug/app.pdb"), vec![1u8; 8000]).expect("write");
    fs::write(root.join("debug/deps/liba.rlib"), vec![2u8; 4000]).expect("write");
    fs::write(root.join("release/app.exe"), vec![3u8; 2500]).expect("write");
    fs::write(root.join("small.txt"), vec![4u8; 100]).expect("write");

    let cancel = AtomicBool::new(false);
    let tree = inspect_dir_tree(root, &cancel);

    assert!(!tree.cancelled);
    assert_eq!(tree.total_bytes, 14_600);
    assert_eq!(tree.total_files, 4);
    assert_eq!(tree.total_dirs, 3); // debug, deps, release

    // Top-level roots sorted descending by size: debug (12000) > release (2500) > small.txt (100)
    assert_eq!(tree.roots.len(), 3);
    let first = tree.node(tree.roots[0]).expect("root 0");
    let second = tree.node(tree.roots[1]).expect("root 1");
    let third = tree.node(tree.roots[2]).expect("root 2");
    assert_eq!(first.name, "debug");
    assert_eq!(first.size_bytes, 12_000);
    assert_eq!(first.file_count, 2);
    assert_eq!(second.name, "release");
    assert_eq!(second.size_bytes, 2500);
    assert_eq!(third.name, "small.txt");
    assert_eq!(third.size_bytes, 100);

    // Largest files leaderboard sorted descending: app.pdb > liba.rlib > app.exe > small.txt
    assert_eq!(tree.largest_files.len(), 4);
    assert_eq!(
        tree.node(tree.largest_files[0]).expect("top 0").name,
        "app.pdb"
    );
    assert_eq!(
        tree.node(tree.largest_files[1]).expect("top 1").name,
        "liba.rlib"
    );
    assert_eq!(
        tree.node(tree.largest_files[2]).expect("top 2").name,
        "app.exe"
    );
}

#[test]
fn matches_nested_files_and_expands_ancestors() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();

    fs::create_dir_all(root.join("a/b/c")).expect("mkdir");
    fs::write(root.join("a/b/c/target_needle.rlib"), vec![0u8; 500]).expect("write");
    fs::write(root.join("other.txt"), vec![0u8; 200]).expect("write");

    let cancel = AtomicBool::new(false);
    let tree = inspect_dir_tree(root, &cancel);
    let (matches, visible) = tree.matching_nodes("needle");

    assert_eq!(matches.len(), 1);
    // visible must include: target_needle.rlib + c + b + a (4 nodes)
    assert_eq!(visible.len(), 4);
    let names: Vec<&str> = visible
        .iter()
        .filter_map(|&id| tree.node(id).map(|n| n.name.as_str()))
        .collect();
    assert!(names.contains(&"a"));
    assert!(names.contains(&"b"));
    assert!(names.contains(&"c"));
    assert!(names.contains(&"target_needle.rlib"));
}

#[test]
fn respects_cancellation_token_immediately() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();
    fs::create_dir_all(root.join("sub")).expect("mkdir");
    fs::write(root.join("sub/file.bin"), vec![1u8; 1024]).expect("write");

    let cancel = AtomicBool::new(true);
    let tree = inspect_dir_tree(root, &cancel);
    assert!(tree.cancelled);
    assert!(tree.roots.is_empty());
}
