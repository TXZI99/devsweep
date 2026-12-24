use devsweep_core::deps::{analyze_project_dependencies, DepSource};
use devsweep_core::rules::Ecosystem;
use std::fs;
use tempfile::tempdir;

#[test]
fn parses_cargo_lock_v4_with_multi_version_and_reverse_search() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();

    fs::write(
        root.join("Cargo.toml"),
        r#"
[package]
name = "sample-app"
version = "0.1.0"

[dependencies]
serde = "1.0"

[dev-dependencies]
tempfile = "3.0"
"#,
    )
    .expect("write Cargo.toml");

    fs::write(
        root.join("Cargo.lock"),
        r#"
version = 4

[[package]]
name = "sample-app"
version = "0.1.0"
dependencies = [
 "serde",
 "tempfile",
]

[[package]]
name = "serde"
version = "1.0.210"
source = "registry+https://github.com/rust-lang/crates.io-index"
dependencies = [
 "serde_derive",
]

[[package]]
name = "serde_derive"
version = "1.0.210"
source = "registry+https://github.com/rust-lang/crates.io-index"
dependencies = [
 "syn 2.0.100",
]

[[package]]
name = "syn"
version = "1.0.109"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "syn"
version = "2.0.100"
source = "registry+https://github.com/rust-lang/crates.io-index"
dependencies = [
 "proc-macro2",
]

[[package]]
name = "proc-macro2"
version = "1.0.90"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "tempfile"
version = "3.15.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#,
    )
    .expect("write Cargo.lock");

    let graph = analyze_project_dependencies(root, Ecosystem::Rust);
    assert_eq!(graph.source, DepSource::CargoLock);
    assert_eq!(graph.direct_count, 2); // serde + tempfile
    assert_eq!(graph.transitive_count, 3); // serde_derive, syn 2.0.100, proc-macro2

    // Verify dev-dependency flag on tempfile
    let tempfile_node = graph
        .nodes
        .iter()
        .find(|n| n.name == "tempfile")
        .expect("tempfile node");
    assert!(tempfile_node.is_dev);

    // Reverse lookup for `proc-macro2` should pull in ancestor chain: serde -> serde_derive -> syn 2.0.100 -> proc-macro2
    let (matches, visible) = graph.matching_subgraph("proc-macro2");
    assert_eq!(matches.len(), 1);
    let visible_names: Vec<&str> = visible
        .iter()
        .filter_map(|&id| graph.node(id).map(|n| n.name.as_str()))
        .collect();
    assert!(visible_names.contains(&"serde"));
    assert!(visible_names.contains(&"serde_derive"));
    assert!(visible_names.contains(&"syn"));
    assert!(visible_names.contains(&"proc-macro2"));
}

#[test]
fn parses_package_lock_v3_with_hoisted_and_nested_deps_and_cycles() {
    let dir = tempdir().expect("tempdir");
    let root = dir.path();

    fs::write(
        root.join("package-lock.json"),
        r#"{
  "name": "web-app",
  "lockfileVersion": 3,
  "packages": {
    "": {
      "name": "web-app",
      "dependencies": {
        "express": "^4.19.0"
      },
      "devDependencies": {
        "vitest": "^2.0.0"
      }
    },
    "node_modules/express": {
      "version": "4.19.2",
      "dependencies": {
        "body-parser": "1.20.2",
        "ms": "2.0.0"
      }
    },
    "node_modules/express/node_modules/ms": {
      "version": "2.0.0"
    },
    "node_modules/body-parser": {
      "version": "1.20.2",
      "dependencies": {
        "ms": "2.1.3",
        "express": "^4.19.0"
      }
    },
    "node_modules/ms": {
      "version": "2.1.3"
    },
    "node_modules/vitest": {
      "version": "2.1.0",
      "dev": true
    }
  }
}"#,
    )
    .expect("write package-lock.json");

    let graph = analyze_project_dependencies(root, Ecosystem::Node);
    assert_eq!(graph.source, DepSource::PackageLockJson);
    assert_eq!(graph.direct_count, 2); // express + vitest
    assert_eq!(graph.transitive_count, 3); // body-parser + ms@2.0.0 + ms@2.1.3

    // Verify cycle-safe reverse lookup works cleanly without infinite loops
    let (matches, visible) = graph.matching_subgraph("ms");
    assert_eq!(matches.len(), 2); // both hoisted 2.1.3 and nested 2.0.0
    assert!(visible.len() >= 4);
}

#[test]
fn parses_uv_lock_and_poetry_lock_and_manifest_fallbacks() {
    // 1. uv.lock
    let uv_dir = tempdir().expect("tempdir");
    fs::write(
        uv_dir.path().join("uv.lock"),
        r#"
version = 1

[[package]]
name = "my-api"
version = "0.1.0"
source = { virtual = "." }
dependencies = [
    { name = "fastapi" },
]

[[package]]
name = "fastapi"
version = "0.115.0"
dependencies = [
    { name = "starlette" },
]

[[package]]
name = "starlette"
version = "0.41.0"
"#,
    )
    .expect("write uv.lock");

    let uv_graph = analyze_project_dependencies(uv_dir.path(), Ecosystem::Python);
    assert_eq!(uv_graph.source, DepSource::UvLock);
    assert_eq!(uv_graph.direct_count, 1);
    assert_eq!(uv_graph.transitive_count, 1);

    // 2. poetry.lock
    let poetry_dir = tempdir().expect("tempdir");
    fs::write(
        poetry_dir.path().join("pyproject.toml"),
        r#"
[tool.poetry.dependencies]
python = "^3.12"
httpx = "^0.27"
"#,
    )
    .expect("write pyproject");
    fs::write(
        poetry_dir.path().join("poetry.lock"),
        r#"
[[package]]
name = "httpx"
version = "0.27.2"

[package.dependencies]
anyio = "*"

[[package]]
name = "anyio"
version = "4.6.0"
"#,
    )
    .expect("write poetry.lock");

    let poetry_graph = analyze_project_dependencies(poetry_dir.path(), Ecosystem::Python);
    assert_eq!(poetry_graph.source, DepSource::PoetryLock);
    assert_eq!(poetry_graph.direct_count, 1);
    assert_eq!(poetry_graph.transitive_count, 1);

    // 3. .NET csproj fallback
    let cs_dir = tempdir().expect("tempdir");
    fs::write(
        cs_dir.path().join("Demo.csproj"),
        r#"<Project Sdk="Microsoft.NET.Sdk">
  <ItemGroup>
    <PackageReference Include="Newtonsoft.Json" Version="13.0.3" />
    <PackageReference Include="Serilog" Version="4.0.0" />
  </ItemGroup>
</Project>"#,
    )
    .expect("write csproj");

    let cs_graph = analyze_project_dependencies(cs_dir.path(), Ecosystem::DotNet);
    assert_eq!(cs_graph.source, DepSource::ManifestOnly("*.csproj"));
    assert_eq!(cs_graph.direct_count, 2);
}
