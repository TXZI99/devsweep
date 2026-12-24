use crate::scanner::Artifact;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteMode {
    #[default]
    Trash,
    Permanent,
    DryRun,
}

impl DeleteMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Trash => "Trash",
            Self::Permanent => "Permanent",
            Self::DryRun => "Dry-Run",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DeleteOutcome {
    pub path: PathBuf,
    pub bytes_freed: u64,
    pub result: Result<(), String>,
}

/// Progress events emitted during batch cleanup.
#[derive(Debug, Clone)]
pub enum CleanEvent {
    Progress {
        completed: usize,
        total: usize,
        freed_bytes: u64,
        current_path: PathBuf,
    },
    Finished {
        freed_bytes: u64,
        removed_paths: Vec<PathBuf>,
        errors: Vec<String>,
        cancelled: bool,
    },
}

/// Deletes a single artifact according to `mode`.
pub fn delete_artifact(artifact: &Artifact, mode: DeleteMode) -> DeleteOutcome {
    let result = match mode {
        DeleteMode::DryRun => Ok(()),
        DeleteMode::Permanent => fs::remove_dir_all(&artifact.path).map_err(|e| e.to_string()),
        DeleteMode::Trash => trash::delete(&artifact.path).map_err(|e| e.to_string()),
    };

    let bytes_freed = if result.is_ok() {
        artifact.size_bytes
    } else {
        0
    };

    DeleteOutcome {
        path: artifact.path.clone(),
        bytes_freed,
        result,
    }
}

/// Cleans a batch of artifacts sequentially while reporting live progress and checking cancellation.
pub fn clean_batch_streaming(
    targets: &[Artifact],
    mode: DeleteMode,
    cancel: &AtomicBool,
    tx: &Sender<CleanEvent>,
) {
    let total = targets.len();
    let mut freed_bytes = 0u64;
    let mut removed_paths = Vec::new();
    let mut errors = Vec::new();

    for (idx, artifact) in targets.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            let _ = tx.send(CleanEvent::Finished {
                freed_bytes,
                removed_paths,
                errors,
                cancelled: true,
            });
            return;
        }

        let outcome = delete_artifact(artifact, mode);
        match outcome.result {
            Ok(()) => {
                freed_bytes = freed_bytes.saturating_add(outcome.bytes_freed);
                removed_paths.push(outcome.path.clone());
            }
            Err(err) => {
                errors.push(format!("{}: {err}", outcome.path.display()));
            }
        }

        let _ = tx.send(CleanEvent::Progress {
            completed: idx + 1,
            total,
            freed_bytes,
            current_path: artifact.path.clone(),
        });
    }

    let _ = tx.send(CleanEvent::Finished {
        freed_bytes,
        removed_paths,
        errors,
        cancelled: false,
    });
}
