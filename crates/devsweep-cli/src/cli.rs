use anyhow::{bail, Result};
use clap::Parser;
use devsweep_core::cleaner::{delete_artifact, DeleteMode};
use devsweep_core::rules::{
    clean_path_display, format_age, format_size, parse_size, ArtifactKind, Ecosystem,
};
use devsweep_core::scanner::{scan_directory, Artifact, ScanOptions};
use std::collections::HashSet;
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "devsweep",
    version,
    about = "Blazing-fast TUI & CLI disk cleaner for developer build artifacts and global caches",
    long_about = "Scan directories in parallel to find and safely clean regenerable developer artifacts \
                  (node_modules, Rust target/, Python .venv/__pycache__, Gradle/Maven, .NET bin/obj, and global dev caches)."
)]
pub struct Cli {
    /// Directory to scan (defaults to current working directory)
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Print results as a formatted table without launching the interactive TUI
    #[arg(short, long)]
    pub list: bool,

    /// Output results as JSON (implies non-interactive mode)
    #[arg(long)]
    pub json: bool,

    /// Include global developer caches (~/.cargo, npm/pnpm, pip/uv, Gradle, NuGet, Go mod cache)
    #[arg(long)]
    pub caches: bool,

    /// Non-interactively delete all matched artifacts (use with --dry-run or --yes)
    #[arg(long)]
    pub clean: bool,

    /// Skip confirmation prompt when using --clean
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Simulate deletion without removing any files
    #[arg(long)]
    pub dry_run: bool,

    /// Move deleted directories to the system Trash / Recycle Bin instead of permanent removal
    #[arg(long)]
    pub trash: bool,

    /// Only include artifacts whose parent project has not been modified for at least N days
    #[arg(long, value_name = "DAYS")]
    pub older_than: Option<u64>,

    /// Minimum artifact size to include (e.g., 50MB, 1GB, 500KB)
    #[arg(long, value_name = "SIZE", default_value = "0")]
    pub min_size: String,

    /// Filter by ecosystems (comma-separated, e.g. rust,node,python,dotnet,go)
    #[arg(short, long, value_delimiter = ',')]
    pub ecosystem: Option<Vec<String>>,

    /// Maximum directory recursion depth
    #[arg(long)]
    pub max_depth: Option<usize>,
}

impl Cli {
    pub fn to_scan_options(&self) -> Result<ScanOptions> {
        let min_size_bytes = parse_size(&self.min_size).map_err(|e| anyhow::anyhow!(e))?;

        let ecosystems = if let Some(ref raw_list) = self.ecosystem {
            let mut set = HashSet::new();
            for item in raw_list {
                match Ecosystem::from_filter(item) {
                    Some(eco) => {
                        set.insert(eco);
                    }
                    None => bail!(
                        "Unknown ecosystem '{item}'. Valid options: rust, node, python, java, dotnet, cpp, flutter, zig, elixir, swift, terraform, go"
                    ),
                }
            }
            Some(set)
        } else {
            None
        };

        Ok(ScanOptions {
            min_size_bytes,
            older_than_days: self.older_than,
            ecosystems,
            max_depth: self.max_depth,
            include_global_caches: self.caches,
        })
    }
}

pub fn run_headless(cli: &Cli, options: &ScanOptions) -> Result<()> {
    let root = cli.path.canonicalize().unwrap_or_else(|_| cli.path.clone());
    let result = scan_directory(&root, options, None);

    if cli.json {
        let json = serde_json::to_string_pretty(&result.artifacts)?;
        println!("{json}");
        return Ok(());
    }

    if result.artifacts.is_empty() {
        println!(
            "No matching developer artifacts found in {} (scanned {} dirs in {:.2}s).",
            root.display(),
            result.dirs_scanned,
            result.elapsed.as_secs_f64()
        );
        return Ok(());
    }

    print_table(&result.artifacts, &root);

    let total_bytes: u64 = result.artifacts.iter().map(|a| a.size_bytes).sum();
    println!(
        "\nFound {} items totaling {} across {} directories in {:.2}s.",
        result.artifacts.len(),
        format_size(total_bytes),
        result.dirs_scanned,
        result.elapsed.as_secs_f64()
    );

    if cli.clean {
        let mode = if cli.dry_run {
            DeleteMode::DryRun
        } else if cli.trash {
            DeleteMode::Trash
        } else {
            DeleteMode::Permanent
        };

        if !cli.yes && mode != DeleteMode::DryRun {
            let action = if mode == DeleteMode::Trash {
                "move to Trash"
            } else {
                "permanently delete"
            };
            print!(
                "\nAbout to {action} {} directories ({}). Continue? [y/N]: ",
                result.artifacts.len(),
                format_size(total_bytes)
            );
            io::stdout().flush()?;
            let mut answer = String::new();
            io::stdin().read_line(&mut answer)?;
            if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
                println!("Aborted.");
                return Ok(());
            }
        }

        let mut freed = 0u64;
        let mut errors = 0usize;
        for artifact in &result.artifacts {
            let outcome = delete_artifact(artifact, mode);
            match outcome.result {
                Ok(()) => {
                    freed += outcome.bytes_freed;
                    let prefix = if mode == DeleteMode::DryRun {
                        "[DRY-RUN]"
                    } else {
                        "[CLEANED]"
                    };
                    println!(
                        "{prefix} {:>10}  {}",
                        format_size(artifact.size_bytes),
                        artifact.path.display()
                    );
                }
                Err(err) => {
                    errors += 1;
                    eprintln!("[ERROR]   {} — {err}", artifact.path.display());
                }
            }
        }

        if mode == DeleteMode::DryRun {
            println!(
                "\nDry run complete. Would free {} across {} items.",
                format_size(freed),
                result.artifacts.len()
            );
        } else {
            println!("\nDone! Freed {} ({} errors).", format_size(freed), errors);
        }
    }

    Ok(())
}

fn print_table(artifacts: &[Artifact], root: &std::path::Path) {
    println!(
        "{:<10} {:<7} {:>10} {:>10}  PATH",
        "ECOSYSTEM", "TYPE", "SIZE", "AGE"
    );
    println!("{}", "-".repeat(86));
    for a in artifacts {
        let kind_tag = match a.kind {
            ArtifactKind::ProjectArtifact => "proj",
            ArtifactKind::GlobalCache => "cache",
        };
        let display_path = a
            .path
            .strip_prefix(root)
            .map(clean_path_display)
            .unwrap_or_else(|_| clean_path_display(&a.path));
        println!(
            "{:<10} {:<7} {:>10} {:>10}  {}",
            a.ecosystem.label(),
            kind_tag,
            format_size(a.size_bytes),
            format_age(a.last_modified),
            display_path
        );
    }
}
