use std::path::Path;
use std::time::{Duration, Instant};

use aa_core::{
    CheckResult, EvidenceReceipt, SandboxConfig, Strictness, TargetInfo, run_sandboxed,
    which_binary,
};

use crate::audit::scan_lang_tree;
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

fn run_optional_step(name: &str, program: &str, args: &[&str], cfg: &SandboxConfig) -> CheckResult {
    if which_binary(program).is_some() {
        run_step(name, program, args, cfg)
    } else {
        CheckResult::degraded(name, format!("{program} not installed on PATH"))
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

    let Some(detected) = lang else {
        checks.push(CheckResult::fail(
            "detect_language",
            "could not detect project language in directory",
            Vec::new(),
        ));
        return EvidenceReceipt::finalize(
            "aa.lang.gate",
            started,
            Some(TargetInfo {
                path: cwd.display().to_string(),
                target_lang: None,
                content_blake3: None,
            }),
            checks,
            Vec::new(),
            Vec::new(),
            strictness,
        );
    };

    if detected == Lang::Rust {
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
    }

    // 1. Zero-compile static anti-pattern audit for ALL 12 languages.
    let audit_findings = scan_lang_tree(cwd, detected);
    if audit_findings.is_empty() {
        checks.push(CheckResult::pass("lang_gate_audit"));
    } else {
        checks.push(CheckResult::fail(
            "lang_gate_audit",
            format!("{} anti-pattern finding(s)", audit_findings.len()),
            audit_findings,
        ));
    }

    // 2. Language-specific format, lint, typecheck, test, and security gates.
    match detected {
        Lang::Rust => {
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
            if cwd.join("deny.toml").is_file() || which_binary("cargo-deny").is_none() {
                checks.push(run_optional_step(
                    "lang_gate_cargo_deny",
                    "cargo-deny",
                    &["check"],
                    &cfg,
                ));
            }
            if cwd.join("Cargo.lock").is_file() || which_binary("cargo-audit").is_none() {
                checks.push(run_optional_step(
                    "lang_gate_cargo_audit",
                    "cargo-audit",
                    &["audit"],
                    &cfg,
                ));
            }
        }
        Lang::Go => {
            match run_sandboxed("gofmt", &["-l", "."], &cfg) {
                Ok(out) if out.exit_code == 0 && out.stdout.trim().is_empty() => {
                    checks.push(CheckResult::pass("lang_gate_gofmt"));
                }
                Ok(out) => checks.push(CheckResult::fail(
                    "lang_gate_gofmt",
                    "unformatted Go files found",
                    out.stdout.lines().map(str::to_owned).collect(),
                )),
                Err(err) => checks.push(CheckResult::fail(
                    "lang_gate_gofmt",
                    err.to_string(),
                    Vec::new(),
                )),
            }
            checks.push(run_step("lang_gate_go_vet", "go", &["vet", "./..."], &cfg));
            checks.push(run_optional_step(
                "lang_gate_golangci_lint",
                "golangci-lint",
                &["run", "./..."],
                &cfg,
            ));
            checks.push(run_step(
                "lang_gate_go_test_race",
                "go",
                &["test", "-race", "./..."],
                &cfg,
            ));
            checks.push(run_optional_step(
                "lang_gate_govulncheck",
                "govulncheck",
                &["./..."],
                &cfg,
            ));
        }
        Lang::Python => {
            checks.push(run_optional_step(
                "lang_gate_ruff_check",
                "ruff",
                &["check", "."],
                &cfg,
            ));
            checks.push(run_optional_step(
                "lang_gate_ruff_fmt",
                "ruff",
                &["format", "--check", "."],
                &cfg,
            ));
            checks.push(run_optional_step("lang_gate_mypy", "mypy", &["."], &cfg));
            checks.push(run_optional_step("lang_gate_pytest", "pytest", &[], &cfg));
        }
        Lang::TypeScript => {
            checks.push(run_optional_step(
                "lang_gate_tsc",
                "tsc",
                &["--noEmit"],
                &cfg,
            ));
            checks.push(run_optional_step(
                "lang_gate_biome",
                "biome",
                &["check", "."],
                &cfg,
            ));
        }
        Lang::JavaScript => {
            checks.push(run_optional_step(
                "lang_gate_biome",
                "biome",
                &["check", "."],
                &cfg,
            ));
        }
        Lang::Cpp => {
            checks.push(run_optional_step(
                "lang_gate_ctest",
                "ctest",
                &["--output-on-failure"],
                &cfg,
            ));
        }
        Lang::Java => {
            if cwd.join("pom.xml").is_file() {
                checks.push(run_optional_step(
                    "lang_gate_mvn_test",
                    "mvn",
                    &["-q", "test"],
                    &cfg,
                ));
            } else {
                checks.push(run_optional_step(
                    "lang_gate_gradle_test",
                    "gradle",
                    &["test"],
                    &cfg,
                ));
            }
        }
        Lang::Kotlin => {
            checks.push(run_optional_step("lang_gate_ktlint", "ktlint", &[], &cfg));
            checks.push(run_optional_step(
                "lang_gate_gradle_test",
                "gradle",
                &["test"],
                &cfg,
            ));
        }
        Lang::CSharp => {
            checks.push(run_optional_step(
                "lang_gate_dotnet_test",
                "dotnet",
                &["test"],
                &cfg,
            ));
        }
        Lang::Zig => {
            checks.push(run_optional_step(
                "lang_gate_zig_fmt",
                "zig",
                &["fmt", "--check", "."],
                &cfg,
            ));
            checks.push(run_optional_step(
                "lang_gate_zig_test",
                "zig",
                &["build", "test"],
                &cfg,
            ));
        }
        Lang::Ruby => {
            checks.push(run_optional_step("lang_gate_rubocop", "rubocop", &[], &cfg));
            checks.push(run_optional_step("lang_gate_rspec", "rspec", &[], &cfg));
        }
        Lang::Php => {
            checks.push(run_optional_step(
                "lang_gate_phpstan",
                "phpstan",
                &["analyse"],
                &cfg,
            ));
            checks.push(run_optional_step("lang_gate_phpunit", "phpunit", &[], &cfg));
        }
    }

    let receipt = EvidenceReceipt::finalize(
        "aa.lang.gate",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: Some(detected.as_str().to_owned()),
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
