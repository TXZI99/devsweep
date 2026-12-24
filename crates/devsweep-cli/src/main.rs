#![deny(clippy::unwrap_used)]

mod cli;
mod tui;

use anyhow::Result;
use clap::Parser;
use cli::{run_headless, Cli};
use devsweep_core::cleaner::DeleteMode;
use tui::run_tui;

fn main() -> Result<()> {
    let cli = Cli::parse();
    let options = cli.to_scan_options()?;

    if cli.list || cli.json || cli.clean {
        run_headless(&cli, &options)
    } else {
        let delete_mode = if cli.dry_run {
            DeleteMode::DryRun
        } else if cli.trash {
            DeleteMode::Trash
        } else {
            DeleteMode::Permanent
        };
        run_tui(cli.path, options, delete_mode)
    }
}
