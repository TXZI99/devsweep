use crate::cleaner::DeleteMode;
use anyhow::Result;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanRootConfig {
    pub path: PathBuf,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub scan_roots: Vec<ScanRootConfig>,
    #[serde(default = "default_true")]
    pub include_global_caches: bool,
    #[serde(default)]
    pub default_delete_mode: DeleteMode,
    #[serde(default)]
    pub min_size_bytes: u64,
    #[serde(default)]
    pub stale_only_30d: bool,
}

fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            scan_roots: Vec::new(),
            include_global_caches: true,
            default_delete_mode: DeleteMode::Trash,
            min_size_bytes: 0,
            stale_only_30d: false,
        }
    }
}

impl AppConfig {
    pub fn default_config_path() -> Option<PathBuf> {
        ProjectDirs::from("", "", "devsweep").map(|dirs| dirs.config_dir().join("config.toml"))
    }

    pub fn load() -> Self {
        Self::default_config_path()
            .and_then(|p| Self::load_from(&p).ok())
            .unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let content = fs::read_to_string(path)?;
        let cfg: Self = toml::from_str(&content)?;
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        if let Some(path) = Self::default_config_path() {
            self.save_to(&path)?;
        }
        Ok(())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = toml::to_string_pretty(self)?;
        fs::write(path, serialized)?;
        Ok(())
    }
}
