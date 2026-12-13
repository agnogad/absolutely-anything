pub mod audit;
pub mod clean;
pub mod doctor;
pub mod gate;
pub mod init;
pub mod templates;
pub mod wrapper;

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    Rust,
    Go,
}

impl Lang {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Go => "go",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectKind {
    Cli,
    Lib,
    Service,
    Workspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    DryRun,
    Apply,
}

/// Auto-detect project language from `Cargo.toml` or `go.mod`.
#[must_use]
pub fn detect_lang(cwd: &Path) -> Option<Lang> {
    if cwd.join("Cargo.toml").is_file() {
        Some(Lang::Rust)
    } else if cwd.join("go.mod").is_file() {
        Some(Lang::Go)
    } else {
        None
    }
}
