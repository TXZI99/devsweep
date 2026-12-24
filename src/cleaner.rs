use crate::scanner::Artifact;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteMode {
    Permanent,
    Trash,
    DryRun,
}

#[derive(Debug, Clone)]
pub struct DeleteOutcome {
    pub path: PathBuf,
    pub bytes_freed: u64,
    pub result: Result<(), String>,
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
