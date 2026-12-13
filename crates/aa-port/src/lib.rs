pub mod analyze;
pub mod bridge;
pub mod diff;
pub mod front_door;
pub mod harness;
pub mod lang_registry;
pub mod record_gate;
pub mod selftest;

use std::fs;
use std::path::{Path, PathBuf};

use aa_core::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowMode {
    Disabled,
    Enabled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortManifest {
    pub unit: String,
    #[serde(default)]
    pub source_lang: Option<String>,
    pub target_lang: String,
    pub source_cmd: String,
    pub target_cmd: String,
    #[serde(default)]
    pub pin_clock: Option<String>,
    pub known_diffs_blake3: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedCase {
    pub case_id: String,
    pub input: Value,
    pub output: Value,
    pub exit_code: i32,
    #[serde(default)]
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDiffEntry {
    pub case_id: String,
    pub reason: String,
}

#[must_use]
pub fn unit_dir(cwd: &Path, unit: &str) -> PathBuf {
    cwd.join(".aa").join("port").join(unit)
}

pub fn load_manifest(cwd: &Path, unit: &str) -> Result<PortManifest, CoreError> {
    let path = unit_dir(cwd, unit).join("port.toml");
    let raw = fs::read_to_string(&path).map_err(|source| CoreError::IoPath { path, source })?;
    Ok(toml::from_str(&raw)?)
}

pub fn save_manifest(cwd: &Path, manifest: &PortManifest) -> Result<PathBuf, CoreError> {
    let dir = unit_dir(cwd, &manifest.unit);
    fs::create_dir_all(&dir).map_err(|source| CoreError::IoPath {
        path: dir.clone(),
        source,
    })?;
    let path = dir.join("port.toml");
    let raw = toml::to_string_pretty(manifest)
        .map_err(|e| CoreError::InvalidConfig(format!("failed to serialize port.toml: {e}")))?;
    fs::write(&path, raw).map_err(|source| CoreError::IoPath {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}
