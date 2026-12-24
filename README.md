# 🧹 devsweep

[![CI](https://github.com/YOUR_USERNAME/devsweep/actions/workflows/ci.yml/badge.svg)](https://github.com/YOUR_USERNAME/devsweep/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)](https://www.rust-lang.org/)

**Reclaim gigabytes of disk space in seconds.**  
`devsweep` is a blazing-fast, parallel TUI & CLI tool written in Rust that scans your machine for regenerable developer build artifacts (`node_modules`, Rust `target/`, Python `.venv`/`__pycache__`, `.NET bin/obj`, Gradle/Maven, Flutter, Zig, Swift, Terraform, and more) and lets you safely sweep them away.

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│  devsweep   PERMANENT   ~/projects                                           │
│  Reclaimable: 42.84 GB  |  Selected: 28.10 GB (6)  |  Freed: 0 B  |  0.34s   │
└──────────────────────────────────────────────────────────────────────────────┘
┌─ Artifacts (14) ─────────────────────────────────────────────────────────────┐
│      Ecosystem       Size       Age  Artifact Path                           │
│                                                                              │
│ ▶ [✓] Rust        8.42 GB   4mo ago  rust-game-engine/target                 │
│   [✓] Rust        5.91 GB   2mo ago  distributed-kv/target                   │
│   [✓] Node        1.84 GB   5mo ago  old-dashboard/node_modules              │
│   [ ] Python      1.22 GB    2d ago  ml-experiments/.venv                    │
│   [✓] Java        940.5 MB  3mo ago  android-demo/build                      │
│   [✓] .NET        612.0 MB  6mo ago  legacy-api/bin                          │
└──────────────────────────────────────────────────────────────────────────────┘
┌──────────────────────────────────────────────────────────────────────────────┐
│  [↑↓/jk] Move  [Space] Select  [a] All  [o] Stale ≥30d  [s] Sort  [d] Clean  │
└──────────────────────────────────────────────────────────────────────────────┘
```

## Why `devsweep`?

- **⚡ Blazing fast parallel scanning** — Powered by `rayon`, pruning matched artifact folders immediately so nested `node_modules` are never scanned twice.
- **🛡️ Safe by design** — Ambiguous directories (`target`, `build`, `bin`, `obj`) are **only** matched when a verified project marker (`Cargo.toml`, `package.json`, `CMakeLists.txt`, `*.csproj`, etc.) exists in the parent directory. Symlinks are never followed.
- **🕒 Stale project detection** — Shows when each project was last touched and lets you press **`o`** in the TUI (or pass `--older-than 30`) to target forgotten projects automatically.
- **🗑️ Permanent or Trash mode** — Fast permanent removal by default (with confirmation), or `--trash` to send directories to your OS Recycle Bin / Trash.
- **🤖 Script-friendly CLI** — Works interactively as a TUI or headlessly with `--list`, `--json`, `--dry-run`, and `--clean --yes`.
- **📦 Single zero-dependency binary** — Runs natively on Windows, macOS, and Linux.

---

## Supported Ecosystems

| Ecosystem | Artifacts Detected | Required Parent Marker |
| :--- | :--- | :--- |
| **Rust** | `target` | `Cargo.toml` |
| **Node.js / JS / TS** | `node_modules`, `.next`, `.nuxt`, `.svelte-kit`, `.turbo`, `.parcel-cache`, `.angular` | `package.json` / `turbo.json` / `angular.json` |
| **Python** | `.venv`, `venv`, `.tox`, `__pycache__`, `.pytest_cache`, `.mypy_cache`, `.ruff_cache` | `pyproject.toml`, `requirements.txt`, `setup.py`, etc. (caches unconditional) |
| **Java / Kotlin** | `.gradle`, `build`, `target` | `build.gradle(.kts)` / `pom.xml` |
| **.NET (C#/F#)** | `bin`, `obj` | `*.csproj`, `*.fsproj`, `*.vbproj` |
| **C / C++** | `build`, `cmake-build-debug`, `cmake-build-release` | `CMakeLists.txt` |
| **Flutter / Dart** | `.dart_tool`, `build` | `pubspec.yaml` |
| **Zig** | `zig-out`, `.zig-cache`, `zig-cache` | `build.zig` |
| **Elixir** | `_build`, `deps` | `mix.exs` |
| **Swift** | `.build` | `Package.swift` |
| **Terraform** | `.terraform` | `*.tf` |

---

## Installation

### From Source (Cargo)

```bash
cargo install --path .
```

### Build Locally

```bash
git clone https://github.com/YOUR_USERNAME/devsweep.git
cd devsweep
cargo build --release
# Binary is at ./target/release/devsweep (or devsweep.exe on Windows)
```

---

## Usage

### Interactive TUI (default)

```bash
# Scan current directory
devsweep

# Scan your entire projects folder
devsweep ~/projects

# Launch TUI using OS Trash / Recycle Bin instead of permanent delete
devsweep ~/projects --trash

# Safe preview mode (nothing gets deleted)
devsweep ~/projects --dry-run
```

### TUI Keyboard Shortcuts

| Key | Action |
| :--- | :--- |
| `↑` / `↓` or `j` / `k` | Navigate list |
| `Space` | Toggle selection |
| `a` | Select / deselect all visible |
| `o` | Auto-select stale projects (untouched ≥ 30 days) |
| `s` | Cycle sort order (`Size ↓`, `Age ↓`, `Path ↑`, `Ecosystem`) |
| `/` | Live filter by path or ecosystem |
| `d` / `Enter` | Clean selected artifacts (opens confirmation modal) |
| `q` / `Esc` | Quit |

### Headless CLI & Automation

```bash
# Print a sorted table without TUI
devsweep ~/projects --list

# Find Rust & Node artifacts larger than 100MB untouched for 30+ days
devsweep ~/projects --list --ecosystem rust,node --min-size 100MB --older-than 30

# Dry-run cleanup
devsweep ~/projects --older-than 60 --clean --dry-run

# Clean everything untouched for 90+ days, moving to Recycle Bin / Trash
devsweep ~/projects --older-than 90 --clean --trash --yes

# Export scan results as JSON for scripting
devsweep ~/projects --json
```

---

## License

MIT — see [LICENSE](LICENSE).
