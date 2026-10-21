//! Instances: a named version plus the settings that make it launch.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use mlc_store::{RootLayout, StoreError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod content;
pub mod mods;

pub const INSTANCE_FILE: &str = "instance.json";

#[derive(Debug, Error)]
pub enum InstanceError {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid instance file at {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("invalid instance: {0}")]
    Invalid(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Instance {
    pub name: String,
    pub version_id: String,
    /// Shared root that holds `versions/`, `libraries/` and `assets/`.
    /// `None` means the launcher root. Imported instances point elsewhere.
    pub root: Option<PathBuf>,
    /// Working directory. `None` means `<instance>/minecraft`.
    pub game_dir: Option<PathBuf>,
    pub java: Option<PathBuf>,
    pub min_memory_mb: Option<u32>,
    pub max_memory_mb: u32,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
    pub username: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub created_at: Option<String>,
}

impl Default for Instance {
    fn default() -> Self {
        Self {
            name: String::new(),
            version_id: String::new(),
            root: None,
            game_dir: None,
            java: None,
            min_memory_mb: None,
            max_memory_mb: 4096,
            jvm_args: Vec::new(),
            game_args: Vec::new(),
            username: "Player".to_string(),
            width: None,
            height: None,
            created_at: None,
        }
    }
}

impl Instance {
    pub fn new(name: &str, version_id: &str) -> Self {
        Self {
            name: name.to_string(),
            version_id: version_id.to_string(),
            created_at: Some(now()),
            ..Self::default()
        }
    }

    pub fn load(dir: &Path) -> Result<Self, InstanceError> {
        let path = dir.join(INSTANCE_FILE);
        let bytes = fs::read(&path).map_err(|error| InstanceError::Io {
            path: path.clone(),
            source: error,
        })?;
        let instance: Self = serde_json::from_slice(&bytes).map_err(|source| InstanceError::Json {
            path: path.clone(),
            source,
        })?;
        if instance.version_id.is_empty() {
            return Err(InstanceError::Invalid("version_id is empty".to_string()));
        }
        Ok(instance)
    }

    pub fn save(&self, dir: &Path) -> Result<(), InstanceError> {
        fs::create_dir_all(dir).map_err(|error| InstanceError::Io {
            path: dir.to_path_buf(),
            source: error,
        })?;
        mlc_store::atomic_write_json(&dir.join(INSTANCE_FILE), self)?;
        Ok(())
    }

    /// Shared root for this instance, given the launcher root.
    pub fn shared_root(&self, launcher_root: &Path) -> PathBuf {
        match &self.root {
            Some(root) => root.clone(),
            None => launcher_root.to_path_buf(),
        }
    }

    pub fn game_dir(&self, instance_dir: &Path) -> PathBuf {
        match &self.game_dir {
            Some(dir) => dir.clone(),
            None => instance_dir.join("minecraft"),
        }
    }

    pub fn natives_dir(&self, instance_dir: &Path) -> PathBuf {
        instance_dir.join("natives")
    }

    pub fn layout(&self, launcher_root: &Path) -> RootLayout {
        RootLayout::new(self.shared_root(launcher_root))
    }
}

fn now() -> String {
    // Seconds since the epoch keeps this dependency-free and machine readable.
    use std::time::{SystemTime, UNIX_EPOCH};
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    seconds.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let dir = std::env::temp_dir().join(format!("mlc-instance-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut instance = Instance::new("test", "1.20.1");
        instance.max_memory_mb = 8192;
        instance.game_args.push("--demo".to_string());
        instance.save(&dir).unwrap();
        let loaded = Instance::load(&dir).unwrap();
        assert_eq!(loaded.version_id, "1.20.1");
        assert_eq!(loaded.max_memory_mb, 8192);
        assert_eq!(loaded.game_args, vec!["--demo"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn resolves_paths() {
        let instance = Instance::new("a", "1.20.1");
        assert_eq!(instance.shared_root(Path::new("/launcher")), PathBuf::from("/launcher"));
        assert_eq!(
            instance.game_dir(Path::new("/launcher/instances/a")),
            PathBuf::from("/launcher/instances/a/minecraft")
        );
    }
}
