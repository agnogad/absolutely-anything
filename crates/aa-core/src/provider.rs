use std::env;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::sandbox::{SandboxConfig, run_sandboxed};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    All,
    Lang,
    Port,
    Re,
    Game,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub name: String,
    pub domain: Domain,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Locate an executable binary on `PATH`.
#[must_use]
pub fn which_binary(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Probe a binary and capture its first version line (fast 3s timeout).
#[must_use]
pub fn probe_binary(name: &str, domain: Domain, version_arg: &str, cwd: &Path) -> ProviderInfo {
    let Some(path) = which_binary(name) else {
        return ProviderInfo {
            name: name.to_owned(),
            domain,
            installed: false,
            path: None,
            version: None,
        };
    };

    let mut cfg = SandboxConfig::new(cwd.to_path_buf());
    cfg.timeout = Duration::from_secs(3);
    cfg.max_output_bytes = 64 * 1024;

    let version = run_sandboxed(name, &[version_arg], &cfg)
        .ok()
        .and_then(|out| {
            let combined = if out.stdout.trim().is_empty() {
                out.stderr
            } else {
                out.stdout
            };
            combined.lines().next().map(|line| line.trim().to_owned())
        })
        .filter(|line| !line.is_empty());

    ProviderInfo {
        name: name.to_owned(),
        domain,
        installed: true,
        path: Some(path.display().to_string()),
        version,
    }
}

/// Detect host providers for a requested domain.
#[must_use]
pub fn doctor_providers(domain: Domain, cwd: &Path) -> Vec<ProviderInfo> {
    let specs: &[(&str, Domain, &str)] = &[
        ("rustc", Domain::Lang, "--version"),
        ("cargo", Domain::Lang, "--version"),
        ("cargo-nextest", Domain::Lang, "--version"),
        ("cargo-deny", Domain::Lang, "--version"),
        ("cargo-audit", Domain::Lang, "--version"),
        ("cargo-machete", Domain::Lang, "--version"),
        ("cargo-gc", Domain::Lang, "--version"),
        ("mold", Domain::Lang, "--version"),
        ("go", Domain::Lang, "version"),
        ("golangci-lint", Domain::Lang, "--version"),
        ("govulncheck", Domain::Lang, "-version"),
        ("node", Domain::Port, "--version"),
        ("python3", Domain::Port, "--version"),
        ("objdump", Domain::Re, "--version"),
        ("rizin", Domain::Re, "-v"),
        ("jadx", Domain::Re, "--version"),
        ("chromium", Domain::Game, "--version"),
        ("google-chrome", Domain::Game, "--version"),
    ];

    specs
        .iter()
        .filter(|(_, d, _)| domain == Domain::All || *d == domain)
        .map(|(name, d, arg)| probe_binary(name, *d, arg, cwd))
        .collect()
}
