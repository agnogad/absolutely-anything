use std::path::Path;
use std::time::{Duration, Instant};

use aa_core::{
    CheckResult, EvidenceReceipt, SandboxConfig, Strictness, TargetInfo, run_sandboxed,
    which_binary,
};

use crate::audit::{scan_go_tree, scan_rust_tree};
use crate::wrapper::detect_rustc_wrappers;
use crate::{Lang, detect_lang};

fn run_step(name: &str, program: &str, args: &[&str], cfg: &SandboxConfig) -> CheckResult {
    match run_sandboxed(program, args, cfg) {
        Ok(out) if out.exit_code == 0 => CheckResult::pass(name),
        Ok(out) => {
            let mut findings = Vec::new();
            for line in out.stderr.lines().chain(out.stdout.lines()).take(20) {
                if !line.trim().is_empty() {
                    findings.push(line.to_owned());
                }
            }
            CheckResult::fail(
                name,
                format!(
                    "`{program} {}` exited with {}",
                    args.join(" "),
                    out.exit_code
                ),
                findings,
            )
        }
        Err(err) => CheckResult::fail(name, err.to_string(), Vec::new()),
    }
}

#[must_use]
pub fn run_gate(
    cwd: &Path,
    explicit_lang: Option<Lang>,
    strictness: Strictness,
    timeout_secs: u64,
) -> EvidenceReceipt {
    let started = Instant::now();
    let lang = explicit_lang.or_else(|| detect_lang(cwd));
    let mut checks = Vec::new();
    let mut env_conflict = false;

    let mut cfg = SandboxConfig::new(cwd.to_path_buf());
    cfg.timeout = Duration::from_secs(timeout_secs);

    match lang {
        Some(Lang::Rust) => {
            let wrappers = detect_rustc_wrappers(cwd);
            if wrappers.conflict {
                env_conflict = true;
                let findings = wrappers
                    .entries
                    .iter()
                    .map(|e| format!("{} => {}", e.source, e.value))
                    .collect();
                checks.push(CheckResult::fail(
                    "rustc_wrapper_conflict",
                    "conflicting RUSTC_WRAPPER settings",
                    findings,
                ));
            } else {
                checks.push(CheckResult::pass("rustc_wrapper_conflict"));
            }

            let audit_findings = scan_rust_tree(cwd);
            if audit_findings.is_empty() {
                checks.push(CheckResult::pass("lang_gate_audit"));
            } else {
                checks.push(CheckResult::fail(
                    "lang_gate_audit",
                    format!("{} anti-pattern finding(s)", audit_findings.len()),
                    audit_findings,
                ));
            }

            checks.push(run_step(
                "lang_gate_fmt",
                "cargo",
                &["fmt", "--all", "--", "--check"],
                &cfg,
            ));
            checks.push(run_step(
                "lang_gate_clippy",
                "cargo",
                &[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
                &cfg,
            ));

            if which_binary("cargo-nextest").is_some() {
                checks.push(run_step(
                    "lang_gate_nextest",
                    "cargo",
                    &["nextest", "run", "--workspace"],
                    &cfg,
                ));
            } else {
                checks.push(run_step(
                    "lang_gate_test",
                    "cargo",
                    &["test", "--workspace"],
                    &cfg,
                ));
            }

            if which_binary("cargo-deny").is_some() && cwd.join("deny.toml").is_file() {
                checks.push(run_step(
                    "lang_gate_cargo_deny",
                    "cargo",
                    &["deny", "check"],
                    &cfg,
                ));
            } else if which_binary("cargo-deny").is_none() {
                checks.push(CheckResult::degraded(
                    "lang_gate_cargo_deny",
                    "cargo-deny not installed on PATH",
                ));
            }

            if which_binary("cargo-audit").is_some() && cwd.join("Cargo.lock").is_file() {
                checks.push(run_step("lang_gate_cargo_audit", "cargo", &["audit"], &cfg));
            } else if which_binary("cargo-audit").is_none() {
                checks.push(CheckResult::degraded(
                    "lang_gate_cargo_audit",
                    "cargo-audit not installed on PATH",
                ));
            }
        }
        Some(Lang::Go) => {
            let audit_findings = scan_go_tree(cwd);
            if audit_findings.is_empty() {
                checks.push(CheckResult::pass("lang_gate_audit"));
            } else {
                checks.push(CheckResult::fail(
                    "lang_gate_audit",
                    format!("{} anti-pattern finding(s)", audit_findings.len()),
                    audit_findings,
                ));
            }

            match run_sandboxed("gofmt", &["-l", "."], &cfg) {
                Ok(out) if out.exit_code == 0 && out.stdout.trim().is_empty() => {
                    checks.push(CheckResult::pass("lang_gate_gofmt"));
                }
                Ok(out) => {
                    let findings: Vec<String> = out
                        .stdout
                        .lines()
                        .filter(|l| !l.trim().is_empty())
                        .map(str::to_owned)
                        .collect();
                    checks.push(CheckResult::fail(
                        "lang_gate_gofmt",
                        "unformatted Go files found",
                        findings,
                    ));
                }
                Err(err) => {
                    checks.push(CheckResult::fail(
                        "lang_gate_gofmt",
                        err.to_string(),
                        Vec::new(),
                    ));
                }
            }

            checks.push(run_step("lang_gate_go_vet", "go", &["vet", "./..."], &cfg));

            if which_binary("golangci-lint").is_some() {
                checks.push(run_step(
                    "lang_gate_golangci_lint",
                    "golangci-lint",
                    &["run", "./..."],
                    &cfg,
                ));
            } else {
                checks.push(CheckResult::degraded(
                    "lang_gate_golangci_lint",
                    "golangci-lint not installed on PATH",
                ));
            }

            checks.push(run_step(
                "lang_gate_go_test_race",
                "go",
                &["test", "-race", "./..."],
                &cfg,
            ));

            if which_binary("govulncheck").is_some() {
                checks.push(run_step(
                    "lang_gate_govulncheck",
                    "govulncheck",
                    &["./..."],
                    &cfg,
                ));
            } else {
                checks.push(CheckResult::degraded(
                    "lang_gate_govulncheck",
                    "govulncheck not installed on PATH",
                ));
            }
        }
        None => {
            checks.push(CheckResult::fail(
                "detect_language",
                "could not detect Rust or Go project in directory",
                Vec::new(),
            ));
        }
    }

    let receipt = EvidenceReceipt::finalize(
        "aa.lang.gate",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: lang.map(|l| l.as_str().to_owned()),
            content_blake3: None,
        }),
        checks,
        Vec::new(),
        Vec::new(),
        strictness,
    );

    if env_conflict {
        receipt.with_env_conflict()
    } else {
        receipt
    }
}
