use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use aa_core::{CheckResult, EvidenceReceipt, Strictness, TargetInfo};

use crate::asar::trace_js_ipc;

fn collect_all_files(root: &Path, out: &mut Vec<PathBuf>) {
    if root.is_file() {
        out.push(root.to_path_buf());
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name();
        if p.is_dir() {
            if matches!(
                name.to_string_lossy().as_ref(),
                ".git" | "target" | "node_modules"
            ) {
                continue;
            }
            collect_all_files(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// CI security gate checking web/desktop builds for leaked `.map` source maps, secrets, and exposed IPC handlers.
#[must_use]
pub fn run_expose_gate(target: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut files = Vec::new();
    collect_all_files(target, &mut files);
    files.sort();

    let mut map_findings = Vec::new();
    let mut secret_findings = Vec::new();
    let mut ipc_findings = Vec::new();

    for file in &files {
        let rel = file
            .strip_prefix(target)
            .unwrap_or(file)
            .display()
            .to_string();
        if rel.ends_with(".map") {
            map_findings.push(format!("{rel}: leaked source map file"));
            continue;
        }
        if let Ok(content) = fs::read_to_string(file) {
            for (idx, line) in content.lines().enumerate() {
                let line_no = idx + 1;
                if line.contains("AKIA") && line.len() >= 20 {
                    secret_findings.push(format!("{rel}:{line_no}: potential AWS access key"));
                }
                if line.contains("ghp_") {
                    secret_findings.push(format!("{rel}:{line_no}: potential GitHub PAT"));
                }
                // ohmyrust:allow HARDCODED_SECRET reason="secret leak detector pattern for PEM headers"
                if line.contains(concat!("-----BEGIN ", "PRIVATE KEY-----")) {
                    secret_findings.push(format!("{rel}:{line_no}: embedded private key"));
                }
            }
            if matches!(
                file.extension().and_then(|e| e.to_str()),
                Some("js" | "mjs" | "cjs" | "ts")
            ) {
                for f in trace_js_ipc(&rel, &content) {
                    if f.kind.starts_with("ipcMain.") {
                        ipc_findings.push(format!("{rel}: exposed {}('{}')", f.kind, f.channel));
                    }
                }
            }
        }
    }

    let mut checks = Vec::new();
    if map_findings.is_empty() {
        checks.push(CheckResult::pass("expose_source_maps"));
    } else {
        checks.push(CheckResult::fail(
            "expose_source_maps",
            format!("{} leaked source map(s) found", map_findings.len()),
            map_findings,
        ));
    }

    if secret_findings.is_empty() {
        checks.push(CheckResult::pass("expose_secret_scan"));
    } else {
        checks.push(CheckResult::fail(
            "expose_secret_scan",
            format!("{} potential secret leak(s) found", secret_findings.len()),
            secret_findings,
        ));
    }

    if ipc_findings.is_empty() {
        checks.push(CheckResult::pass("expose_ipc_surface"));
    } else {
        checks.push(CheckResult::degraded(
            "expose_ipc_surface",
            format!(
                "{} Electron ipcMain handler(s) detected; verify allowlist",
                ipc_findings.len()
            ),
        ));
    }

    EvidenceReceipt::finalize(
        "aa.re.expose_gate",
        started,
        Some(TargetInfo {
            path: target.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        Vec::new(),
        vec![
            "Heuristic secret patterns only; pair with dedicated secret scanners in CI.".to_owned(),
        ],
        strictness,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expose_gate_catches_leaked_sourcemap() {
        let dir = std::env::temp_dir().join(format!("aa-re-expose-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("bundle.js.map"), "{}").unwrap();

        let receipt = run_expose_gate(&dir, Strictness::Normal);
        assert_eq!(receipt.exit_code, 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
