use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use aa_core::{
    CheckResult, EvidenceItem, EvidenceReceipt, SandboxConfig, Strictness, TargetInfo,
    run_sandboxed, which_binary,
};

use crate::{ApplyMode, Lang, detect_lang};

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0_u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total = total.saturating_add(dir_size_bytes(&p));
        } else if let Ok(meta) = entry.metadata() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

fn clean_dirs(
    cwd: &Path,
    rel_dirs: &[&str],
    mode: ApplyMode,
    checks: &mut Vec<CheckResult>,
    evidence: &mut Vec<EvidenceItem>,
) {
    let mut total_bytes = 0_u64;
    let mut existing = Vec::new();
    for rel in rel_dirs {
        let p = cwd.join(rel);
        if p.exists() {
            total_bytes = total_bytes.saturating_add(dir_size_bytes(&p));
            existing.push(p);
        }
    }
    let mb = total_bytes / (1024 * 1024);
    evidence.push(EvidenceItem {
        kind: "cache_usage".to_owned(),
        artifact: rel_dirs.join(", "),
        blake3: None,
        summary: Some(format!("{mb} MiB across {} dir(s)", existing.len())),
    });

    match mode {
        ApplyMode::DryRun => checks.push(CheckResult::pass("clean_dry_run")),
        ApplyMode::Apply => {
            let mut errs = Vec::new();
            for p in existing {
                if let Err(err) = fs::remove_dir_all(&p) {
                    errs.push(format!("{}: {err}", p.display()));
                }
            }
            if errs.is_empty() {
                checks.push(CheckResult::pass("clean_cache_dirs"));
            } else {
                checks.push(CheckResult::fail(
                    "clean_cache_dirs",
                    "failed to remove cache dirs",
                    errs,
                ));
            }
        }
    }
}

#[must_use]
pub fn run_clean(cwd: &Path, explicit_lang: Option<Lang>, mode: ApplyMode) -> EvidenceReceipt {
    let started = Instant::now();
    let lang = explicit_lang.or_else(|| detect_lang(cwd));
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    match lang {
        Some(Lang::Rust) => {
            let target_dir = cwd.join("target");
            let before_mb = if target_dir.exists() {
                dir_size_bytes(&target_dir) / (1024 * 1024)
            } else {
                0
            };
            evidence.push(EvidenceItem {
                kind: "target_usage".to_owned(),
                artifact: target_dir.display().to_string(),
                blake3: None,
                summary: Some(format!("{before_mb} MiB before clean")),
            });
            match mode {
                ApplyMode::DryRun => checks.push(CheckResult::pass("clean_dry_run")),
                ApplyMode::Apply => {
                    let mut cfg = SandboxConfig::new(cwd.to_path_buf());
                    cfg.timeout = Duration::from_secs(60);
                    let args: &[&str] = if which_binary("cargo-gc").is_some() {
                        &["gc"]
                    } else {
                        &["clean"]
                    };
                    match run_sandboxed("cargo", args, &cfg) {
                        Ok(out) if out.exit_code == 0 => {
                            checks.push(CheckResult::pass("rust_clean"))
                        }
                        Ok(out) => checks.push(CheckResult::fail(
                            "rust_clean",
                            format!("cargo exited {}", out.exit_code),
                            vec![out.stderr],
                        )),
                        Err(err) => checks.push(CheckResult::fail(
                            "rust_clean",
                            err.to_string(),
                            Vec::new(),
                        )),
                    }
                }
            }
        }
        Some(Lang::Go) => match mode {
            ApplyMode::DryRun => {
                evidence.push(EvidenceItem {
                    kind: "planned_clean".to_owned(),
                    artifact: "go cache + testcache".to_owned(),
                    blake3: None,
                    summary: Some("would run `go clean -cache -testcache`".to_owned()),
                });
                checks.push(CheckResult::pass("clean_dry_run"));
            }
            ApplyMode::Apply => {
                let mut cfg = SandboxConfig::new(cwd.to_path_buf());
                cfg.timeout = Duration::from_secs(60);
                match run_sandboxed("go", &["clean", "-cache", "-testcache"], &cfg) {
                    Ok(out) if out.exit_code == 0 => checks.push(CheckResult::pass("go_clean")),
                    Ok(out) => checks.push(CheckResult::fail(
                        "go_clean",
                        format!("go clean exited {}", out.exit_code),
                        vec![out.stderr],
                    )),
                    Err(err) => {
                        checks.push(CheckResult::fail("go_clean", err.to_string(), Vec::new()))
                    }
                }
            }
        },
        Some(Lang::Python) => clean_dirs(
            cwd,
            &["__pycache__", ".pytest_cache", ".ruff_cache", ".mypy_cache"],
            mode,
            &mut checks,
            &mut evidence,
        ),
        Some(Lang::TypeScript | Lang::JavaScript) => {
            clean_dirs(
                cwd,
                &["dist", ".next", ".turbo", ".vite"],
                mode,
                &mut checks,
                &mut evidence,
            );
        }
        Some(Lang::Cpp | Lang::Java | Lang::Kotlin) => {
            clean_dirs(cwd, &["build", "target"], mode, &mut checks, &mut evidence);
        }
        Some(Lang::CSharp) => clean_dirs(cwd, &["bin", "obj"], mode, &mut checks, &mut evidence),
        Some(Lang::Zig) => {
            clean_dirs(
                cwd,
                &[".zig-cache", "zig-out"],
                mode,
                &mut checks,
                &mut evidence,
            );
        }
        Some(Lang::Ruby | Lang::Php) => {
            clean_dirs(
                cwd,
                &["tmp", ".phpunit.cache"],
                mode,
                &mut checks,
                &mut evidence,
            );
        }
        None => checks.push(CheckResult::fail(
            "detect_language",
            "could not detect project language",
            Vec::new(),
        )),
    }

    EvidenceReceipt::finalize(
        "aa.lang.clean",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: lang.map(|l| l.as_str().to_owned()),
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}
