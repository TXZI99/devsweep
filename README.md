<p align="center">
  <img src="crates/devsweep-gui/assets/icon.png" alt="devsweep icon" width="76" />
</p>

<h1 align="center">devsweep</h1>

<p align="center">
  <strong>Reclaim gigabytes of developer disk space in seconds — and inspect why your projects are bloated.</strong>
</p>

<p align="center">
  <a href="https://github.com/TXZI99/devsweep/actions/workflows/ci.yml"><img src="https://github.com/TXZI99/devsweep/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/TXZI99/devsweep/releases"><img src="https://img.shields.io/github/v/release/TXZI99/devsweep?color=4c8df6" alt="Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT" /></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/built%20with-Rust-orange.svg" alt="Built with Rust" /></a>
</p>

<p align="center">
  <img src="docs/screenshot-gui.jpg" alt="devsweep native Rust desktop workbench scanning 124,872 directories in 5.04s with live Cargo.lock transitive dependency tree" width="100%" />
</p>

`devsweep` ships as both a **pure-Rust native GPU-accelerated Desktop Workbench (`devsweep-gui`, ~4.3 MB)** and an **ultra-lean CLI / TUI (`devsweep`, ~1.0 MB)**, backed by a shared parallel Rust engine (`devsweep-core`). Zero Electron, zero WebView bloat.

---

## Highlights

- **Native Desktop Workbench (`devsweep-gui`)**: Pure Rust (`egui` / `eframe`), zero Electron or WebView2 bloat, instant cold start, native OS folder picker with saved multi-root scan profiles, live streaming scan results, instant Cancel, and a 60 FPS virtualized table.
- **File & Subfolder Size Breakdown (`Files` Tab)**: Click any project artifact or global cache to inspect exact subfolder and file sizes in a virtualized **Tree** view (sorted largest-first with proportional heat bars and `%` shares) or jump straight to the **Largest Files** (Top 200) leaderboard. Double-click any file to reveal its folder.
- **Full Transitive Lockfile Dependency Tree**: Click any project in the Desktop Workbench to inspect its real parsed dependency tree (`Cargo.lock` v3/v4, `package-lock.json` v2/v3, `uv.lock`, `poetry.lock`, plus manifest fallbacks for `.NET`, `Go`, and `Flutter`) with live reverse-lookup search (*"why is this package installed?"*).
- **Global Developer Cache Scanner**: Discover and reclaim 15–50+ GB hidden in `~/.cargo`, `npm`, `pnpm`, `yarn`, `pip`, `uv`, `Gradle`, `Maven`, `NuGet`, and `Go` module caches.
- **Safe by Design**:
  - Ambiguous folder names (`target`, `build`, `bin`, `obj`) only match when a verified project marker (`Cargo.toml`, `package.json`, `CMakeLists.txt`, `*.csproj`, etc.) exists in the parent directory.
  - Symlinks are never followed.
  - Defaults to **OS Trash / Recycle Bin** in the desktop app, with one-click switching to **Permanent** or **Dry-Run** and mandatory confirmation modals.
- **Blazing-Fast Parallel Engine**: Multi-root deduplicated `rayon` traversal that prunes matched artifact folders immediately so nested `node_modules` are never scanned twice.

---

## Workspace Architecture

| Crate | Binary | Purpose |
| :--- | :--- | :--- |
| `crates/devsweep-core` | *(library)* | Parallel streaming scanner, global cache resolver, lockfile dependency graph parsers, cleaner, TOML config |
| `crates/devsweep-cli` | `devsweep` | Ultra-lean (~1.5 MB) interactive `ratatui` TUI & scriptable CLI (`--list`, `--json`, `--caches`, `--clean`) |
| `crates/devsweep-gui` | `devsweep-gui` | Native GPU-accelerated 3-pane desktop workbench (`egui` / `eframe` + native OS folder dialog) |

---

## Supported Ecosystems & Global Caches

| Ecosystem | Project Artifacts | Lockfile / Dependency Tree | Global Caches (`--caches` / GUI) |
| :--- | :--- | :--- | :--- |
| **Rust** | `target` | `Cargo.lock` (v3/v4, workspace-aware) | `~/.cargo/registry/{cache,src}`, `~/.cargo/git/checkouts` |
| **Node.js / TS** | `node_modules`, `.next`, `.nuxt`, `.svelte-kit`, `.turbo`, `.parcel-cache`, `.angular` | `package-lock.json` (v2/v3 hoisted & nested) | `npm-cache`, `pnpm/store`, `Yarn` cache |
| **Python** | `.venv`, `venv`, `.tox`, `__pycache__`, `.pytest_cache`, `.mypy_cache`, `.ruff_cache` | `uv.lock`, `poetry.lock`, `pyproject.toml`, `requirements.txt` | `pip` cache, `uv` cache |
| **Java / Kotlin** | `.gradle`, `build`, `target` (`pom.xml`) | — | `~/.gradle/caches`, `~/.m2/repository` |
| **.NET** | `bin`, `obj` | `*.csproj` / `*.fsproj` manifest | `~/.nuget/packages` |
| **Go** | — | `go.mod` manifest | `GOMODCACHE` (`~/go/pkg/mod/cache`) |
| **C / C++** | `build`, `cmake-build-debug`, `cmake-build-release` | — | — |
| **Flutter / Dart** | `.dart_tool`, `build` | `pubspec.yaml` manifest | — |
| **Zig / Elixir / Swift / Terraform** | `zig-out`, `.zig-cache`, `_build`, `deps`, `.build`, `.terraform` | — | — |

---

## Installation

### Prebuilt Binaries (Recommended)

Download the latest **`devsweep-gui`** (Desktop Workbench — ~4.3 MB) or **`devsweep-cli`** (Terminal CLI/TUI — ~1.0 MB) archive for Windows, macOS, or Linux from [GitHub Releases](https://github.com/TXZI99/devsweep/releases).

### Quick Install with Cargo

```bash
# Install Terminal CLI / TUI directly from GitHub
cargo install --git https://github.com/TXZI99/devsweep devsweep-cli

# Install Native Desktop Workbench directly from GitHub
cargo install --git https://github.com/TXZI99/devsweep devsweep-gui
```

### Build From Source

```bash
git clone https://github.com/TXZI99/devsweep.git
cd devsweep

# Build both CLI and Native Desktop GUI
cargo build --workspace --release

# Binaries:
#   ./target/release/devsweep       (CLI / TUI)
#   ./target/release/devsweep-gui   (Desktop Workbench)
```

---

## Usage

### Desktop Workbench

Launch `devsweep-gui` (double-click `devsweep-gui.exe` on Windows — opens directly without a console window):
1. Click **+ Add** in **Scan Folders** to add one or more project directories (persisted automatically).
2. Keep **Include Global Caches** checked to also scan `~/.cargo`, `npm`, `pip`/`uv`, `Gradle`, `NuGet`, and `Go` caches.
3. Click **Scan** to stream results live, click any row to inspect its **Transitive Lockfile Dependency Tree**, and choose **Trash**, **Permanent**, or **Dry-Run** before cleaning.

### CLI & Interactive TUI

```bash
# Launch interactive terminal TUI
devsweep ~/projects

# Include global developer caches in TUI or table output
devsweep ~/projects --caches
devsweep ~/projects --list --caches

# Find Rust & Node artifacts > 100MB untouched for 30+ days
devsweep ~/projects --list --ecosystem rust,node --min-size 100MB --older-than 30

# Safe dry-run cleanup
devsweep ~/projects --older-than 60 --clean --dry-run

# Export JSON for scripting
devsweep ~/projects --json --caches
```

---

## Contributing & Changelog

- See [CONTRIBUTING.md](CONTRIBUTING.md) for adding new ecosystems, global caches, or lockfile parsers.
- See [CHANGELOG.md](CHANGELOG.md) for release history.

## License

MIT — see [LICENSE](LICENSE).
