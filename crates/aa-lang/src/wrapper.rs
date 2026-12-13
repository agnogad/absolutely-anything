use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrapperEntry {
    pub source: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrapperAudit {
    pub entries: Vec<WrapperEntry>,
    pub conflict: bool,
    pub distinct_wrappers: Vec<String>,
}

fn extract_wrapper_from_cargo_config(path: &Path) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let value: toml::Value = toml::from_str(&raw).ok()?;
    value
        .get("build")
        .and_then(|b| b.get("rustc-wrapper"))
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn home_cargo_config() -> Option<PathBuf> {
    env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo").join("config.toml"))
}

/// Detect configured `RUSTC_WRAPPER` values across env, project `.cargo/config.toml`, and `~/.cargo/config.toml`.
#[must_use]
pub fn detect_rustc_wrappers(cwd: &Path) -> WrapperAudit {
    let mut entries = Vec::new();

    if let Ok(env_val) = env::var("RUSTC_WRAPPER") {
        let trimmed = env_val.trim();
        if !trimmed.is_empty() {
            entries.push(WrapperEntry {
                source: "env:RUSTC_WRAPPER".to_owned(),
                value: trimmed.to_owned(),
            });
        }
    }

    let project_cfg = cwd.join(".cargo").join("config.toml");
    if let Some(val) = extract_wrapper_from_cargo_config(&project_cfg) {
        entries.push(WrapperEntry {
            source: format!("project:{}", project_cfg.display()),
            value: val,
        });
    }

    if let Some(home_cfg) = home_cargo_config()
        && home_cfg != project_cfg
        && let Some(val) = extract_wrapper_from_cargo_config(&home_cfg)
    {
        entries.push(WrapperEntry {
            source: "home:~/.cargo/config.toml".to_owned(),
            value: val,
        });
    }

    let distinct: BTreeSet<String> = entries
        .iter()
        .map(|e| {
            Path::new(&e.value)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&e.value)
                .to_owned()
        })
        .collect();

    let distinct_wrappers: Vec<String> = distinct.into_iter().collect();
    let conflict = distinct_wrappers.len() > 1;

    WrapperAudit {
        entries,
        conflict,
        distinct_wrappers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_project_config_wrapper() {
        let dir = std::env::temp_dir().join(format!("aa-wrapper-test-{}", std::process::id()));
        let cargo_dir = dir.join(".cargo");
        fs::create_dir_all(&cargo_dir).unwrap();
        fs::write(
            cargo_dir.join("config.toml"),
            "[build]\nrustc-wrapper = \"kache\"\n",
        )
        .unwrap();

        let val = extract_wrapper_from_cargo_config(&cargo_dir.join("config.toml"));
        assert_eq!(val.as_deref(), Some("kache"));
        let _ = fs::remove_dir_all(&dir);
    }
}
