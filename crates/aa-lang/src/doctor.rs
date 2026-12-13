use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, Domain, EvidenceReceipt, Strictness, TargetInfo, probe_binary};

use crate::wrapper::detect_rustc_wrappers;
use crate::{Lang, detect_lang};

#[must_use]
pub fn run_doctor(
    cwd: &Path,
    explicit_lang: Option<Lang>,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let resolved = explicit_lang.or_else(|| detect_lang(cwd));
    let mut checks = Vec::new();
    let mut env_conflict = false;

    match resolved {
        Some(Lang::Rust) => {
            check_rust_doctor(cwd, &mut checks, &mut env_conflict);
        }
        Some(Lang::Go) => {
            check_go_doctor(cwd, &mut checks);
        }
        None => {
            check_rust_doctor(cwd, &mut checks, &mut env_conflict);
            check_go_doctor(cwd, &mut checks);
        }
    }

    let target = Some(TargetInfo {
        path: cwd.display().to_string(),
        target_lang: resolved.map(|l| l.as_str().to_owned()),
        content_blake3: None,
    });

    let receipt = EvidenceReceipt::finalize(
        "aa.lang.doctor",
        started,
        target,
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

fn check_rust_doctor(cwd: &Path, checks: &mut Vec<CheckResult>, env_conflict: &mut bool) {
    let wrappers = detect_rustc_wrappers(cwd);
    if wrappers.conflict {
        *env_conflict = true;
        let findings = wrappers
            .entries
            .iter()
            .map(|e| format!("{} => {}", e.source, e.value))
            .collect();
        checks.push(CheckResult::fail(
            "rustc_wrapper_conflict",
            format!(
                "conflicting RUSTC_WRAPPER values detected: {}",
                wrappers.distinct_wrappers.join(", ")
            ),
            findings,
        ));
    } else {
        checks.push(CheckResult::pass("rustc_wrapper_conflict"));
    }

    for (bin, arg, required) in [
        ("rustc", "--version", true),
        ("cargo", "--version", true),
        ("cargo-nextest", "--version", false),
        ("cargo-deny", "--version", false),
        ("cargo-audit", "--version", false),
        ("cargo-machete", "--version", false),
        ("cargo-gc", "--version", false),
        ("mold", "--version", false),
    ] {
        let info = probe_binary(bin, Domain::Lang, arg, cwd);
        if info.installed {
            checks.push(CheckResult::pass(format!("tool_{bin}")));
        } else if required {
            *env_conflict = true;
            checks.push(CheckResult::fail(
                format!("tool_{bin}"),
                format!("{bin} not installed on PATH"),
                Vec::new(),
            ));
        } else {
            checks.push(CheckResult::degraded(
                format!("tool_{bin}"),
                format!("{bin} not installed on PATH"),
            ));
        }
    }
}

fn check_go_doctor(cwd: &Path, checks: &mut Vec<CheckResult>) {
    for (bin, arg, required) in [
        ("go", "version", true),
        ("golangci-lint", "--version", false),
        ("govulncheck", "-version", false),
    ] {
        let info = probe_binary(bin, Domain::Lang, arg, cwd);
        if info.installed {
            checks.push(CheckResult::pass(format!("tool_{bin}")));
        } else if required {
            checks.push(CheckResult::fail(
                format!("tool_{bin}"),
                format!("{bin} not installed on PATH"),
                Vec::new(),
            ));
        } else {
            checks.push(CheckResult::degraded(
                format!("tool_{bin}"),
                format!("{bin} not installed on PATH"),
            ));
        }
    }
}
