use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, Domain, EvidenceReceipt, Strictness, TargetInfo, probe_binary};

use crate::wrapper::detect_rustc_wrappers;
use crate::{Lang, detect_lang};

fn probe_tools(
    cwd: &Path,
    specs: &[(&str, &str, bool)],
    checks: &mut Vec<CheckResult>,
    env_conflict: &mut bool,
) {
    for &(bin, arg, required) in specs {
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
        Some(Lang::Rust) => check_rust_doctor(cwd, &mut checks, &mut env_conflict),
        Some(Lang::Go) => probe_tools(
            cwd,
            &[
                ("go", "version", true),
                ("golangci-lint", "--version", false),
                ("govulncheck", "-version", false),
            ],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::Python) => probe_tools(
            cwd,
            &[
                ("python3", "--version", true),
                ("ruff", "--version", false),
                ("mypy", "--version", false),
                ("pytest", "--version", false),
                ("uv", "--version", false),
            ],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::TypeScript) => probe_tools(
            cwd,
            &[
                ("node", "--version", true),
                ("tsc", "--version", false),
                ("biome", "--version", false),
                ("eslint", "--version", false),
                ("bun", "--version", false),
            ],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::JavaScript) => probe_tools(
            cwd,
            &[
                ("node", "--version", true),
                ("biome", "--version", false),
                ("eslint", "--version", false),
                ("bun", "--version", false),
            ],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::Cpp) => probe_tools(
            cwd,
            &[
                ("c++", "--version", true),
                ("cmake", "--version", false),
                ("clang-format", "--version", false),
                ("clang-tidy", "--version", false),
            ],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::Java) => probe_tools(
            cwd,
            &[
                ("java", "-version", true),
                ("javac", "-version", false),
                ("mvn", "--version", false),
                ("gradle", "--version", false),
            ],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::Kotlin) => probe_tools(
            cwd,
            &[
                ("java", "-version", true),
                ("kotlinc", "-version", false),
                ("ktlint", "--version", false),
                ("gradle", "--version", false),
            ],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::CSharp) => probe_tools(
            cwd,
            &[("dotnet", "--version", true)],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::Zig) => probe_tools(
            cwd,
            &[("zig", "version", true)],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::Ruby) => probe_tools(
            cwd,
            &[
                ("ruby", "--version", true),
                ("rubocop", "--version", false),
                ("bundle", "--version", false),
            ],
            &mut checks,
            &mut env_conflict,
        ),
        Some(Lang::Php) => probe_tools(
            cwd,
            &[
                ("php", "--version", true),
                ("composer", "--version", false),
                ("phpstan", "--version", false),
            ],
            &mut checks,
            &mut env_conflict,
        ),
        None => {
            check_rust_doctor(cwd, &mut checks, &mut env_conflict);
            probe_tools(
                cwd,
                &[
                    ("go", "version", false),
                    ("python3", "--version", false),
                    ("node", "--version", false),
                    ("zig", "version", false),
                    ("java", "-version", false),
                    ("dotnet", "--version", false),
                ],
                &mut checks,
                &mut env_conflict,
            );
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

    probe_tools(
        cwd,
        &[
            ("rustc", "--version", true),
            ("cargo", "--version", true),
            ("cargo-nextest", "--version", false),
            ("cargo-deny", "--version", false),
            ("cargo-audit", "--version", false),
            ("cargo-machete", "--version", false),
            ("cargo-gc", "--version", false),
            ("mold", "--version", false),
        ],
        checks,
        env_conflict,
    );
}
