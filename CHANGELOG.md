# Changelog

All notable changes to `devsweep` are documented in this file.

## [0.2.2] - 2026-12-25

### Added
- **File & Subfolder Size Breakdown (`Files` tab in Inspector)**: Parallel `devsweep-core::fs_tree` engine with two virtualized views inside the desktop inspector — **Tree** (size-sorted expandable folders & files with proportional heat bars and `%` shares) and **Largest Files** (instant Top 200 heaviest files leaderboard), live search, double-click to open containing folder, and auto-activation when inspecting Global Developer Caches.

## [0.2.1] - 2026-12-25

### Added
- Custom `DE` + broom-`V` brand icon embedded into both the native window/taskbar (`icon_64.rgba`) and Windows executable resource (`icon.ico`).
- High-contrast desktop workbench screenshot in `README.md` and 1280x640 GitHub Social Preview banner (`docs/social-preview.png`).
- `CONTRIBUTING.md`, `CHANGELOG.md`, and GitHub Issue templates (bug report & ecosystem request).

## [0.2.0] - 2026-12-25

### Added
- **Native Desktop Workbench (`devsweep-gui`)**: Pure-Rust GPU-accelerated desktop app built with `egui` / `eframe` (~4.3 MB single binary, zero Electron/WebView bloat, custom icon, no background console window on Windows).
- **Multi-Root Folder Profiles**: Native OS folder picker (`+ Add`), enable/disable toggles, overlapping root deduplication, and automatic TOML persistence (`config.toml`).
- **Global Developer Cache Scanner**: Discovers and cleans global caches across Rust (`~/.cargo`), Node (`npm`, `pnpm`, `yarn`), Python (`pip`, `uv`), Java (`Gradle`, `Maven`), .NET (`NuGet`), and Go (`pkg/mod`). Available in GUI and via CLI `--caches`.
- **Transitive Lockfile Dependency Tree Inspector**: Deterministic typed `serde` parsers for `Cargo.lock` (v3/v4, workspace-aware), `package-lock.json` (v2/v3 hoisted & nested resolution + v1), `uv.lock`, and `poetry.lock`, plus manifest fallbacks for `.NET`, `Go`, and `Flutter`. Includes live reverse-lookup search (`Pulled in by`), cycle safety, `cargo tree`-style `(*)` diamond-DAG deduplication, and `O(visible_rows)` virtualized rendering.
- **Safe-by-Default Cleanup UX**: Defaults to OS Trash / Recycle Bin in GUI with one-click switching to Permanent or Dry-Run, mandatory confirmation modals, live streaming scan/clean progress, and instant cancellation tokens.
- **Cargo Workspace Architecture**: Clean 3-crate split (`devsweep-core`, `devsweep-cli`, `devsweep-gui`) keeping `devsweep` CLI at ~1.04 MB with zero GUI dependencies.

### Performance
- Bounded `cores - 1` Rayon scanning pool to keep desktop UI silky smooth during large disk walks (e.g., 124,000+ directories scanned in ~5s).
- Preformatted table row views, cached KPI/breakdown aggregates, typed serde lockfile deserialization, trimmed GUI crate features, and `panic = "abort"` release builds.

## [0.1.0] - 2026-12-25

### Added
- Initial release of `devsweep` parallel CLI & interactive `ratatui` TUI disk cleaner supporting 11 developer ecosystems with verified parent project marker safety.
