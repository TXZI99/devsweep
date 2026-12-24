# Contributing to `devsweep`

Contributions are very welcome — especially new ecosystem artifact rules, lockfile parsers, and global cache paths!

## Workspace Layout

```text
crates/
├── devsweep-core/   # Engine: rules, global caches, streaming scanner, lockfile parsers, cleaner, config
├── devsweep-cli/    # Terminal CLI & ratatui TUI (`devsweep`)
└── devsweep-gui/    # Pure-Rust native egui/eframe Desktop Workbench (`devsweep-gui`)
```

## Adding a New Ecosystem or Artifact Rule

1. Add the ecosystem variant (if new) in `crates/devsweep-core/src/rules.rs`.
2. Add an `ArtifactRule` entry in `RULES`. **Important safety rule:** any ambiguous directory name (`build`, `target`, `dist`, `bin`, `obj`, `out`) **must** require a verified `ParentMarker` file in the parent directory so personal folders are never matched.
3. Add a `rebuild_hint` explaining how the artifact regenerates.
4. Add a unit/integration test in `crates/devsweep-core/tests/scanner_tests.rs`.

## Adding a New Lockfile Parser

1. Add a dedicated module under `crates/devsweep-core/src/deps/` using typed `serde` structs (avoid regexes or heavy dynamic ASTs).
2. Populate `GraphBuilder` with accurate direct vs. transitive edges.
3. Add fixture tests in `crates/devsweep-core/tests/deps_tests.rs` including cycle/multi-version edge cases.

## Local Verification Checklist

Before opening a pull request, ensure all checks pass with zero warnings:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
```

Note: Production code in all three crates enforces `#![deny(clippy::unwrap_used)]`.
