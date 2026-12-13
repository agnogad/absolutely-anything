use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aa_core::{
    CheckResult, EvidenceItem, EvidenceReceipt, SandboxConfig, Strictness, TargetInfo, hash_bytes,
    run_sandboxed,
};

fn collect_code_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if p.is_dir() {
            if name_str.starts_with('.')
                || matches!(
                    name_str.as_ref(),
                    "target"
                        | "node_modules"
                        | "dist"
                        | "build"
                        | "vendor"
                        | "tests"
                        | "__pycache__"
                )
            {
                continue;
            }
            collect_code_files(&p, out);
        } else if matches!(
            p.extension().and_then(|e| e.to_str()),
            Some("ts" | "tsx" | "js" | "mjs" | "py" | "rs" | "go")
        ) && !name_str.ends_with(".min.js")
        {
            out.push(p);
        }
    }
}

/// Statically scan source files for common hot-path performance anti-patterns (loop allocations, O(n^2) lookups).
#[must_use]
pub fn scan_hotspots(cwd: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect_code_files(cwd, &mut files);
    files.sort();

    let mut findings = Vec::new();
    for file in files {
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let rel = file
            .strip_prefix(cwd)
            .unwrap_or(&file)
            .display()
            .to_string();
        let mut loop_window = 0_usize;

        for (idx, line) in content.lines().enumerate() {
            let trimmed = line.trim();
            let line_no = idx + 1;
            if trimmed.starts_with("for ")
                || trimmed.starts_with("for(")
                || trimmed.starts_with("while ")
                || trimmed.starts_with("while(")
                || trimmed.contains(".map(")
                || trimmed.contains(".filter(")
            {
                loop_window = 12;
            } else {
                loop_window = loop_window.saturating_sub(1);
            }

            if loop_window > 0 {
                if trimmed.contains(".includes(") || trimmed.contains(".indexOf(") {
                    findings.push(format!(
                        "{rel}:{line_no} PERF_LOOKUP_IN_LOOP: O(n^2) .includes()/.indexOf() inside loop; index with Set/HashSet"
                    ));
                }
                if trimmed.contains("new Intl.NumberFormat(")
                    || trimmed.contains("new RegExp(")
                    || trimmed.contains("Regex::new(")
                    || trimmed.contains("re.compile(")
                {
                    findings.push(format!(
                        "{rel}:{line_no} PERF_ALLOC_IN_LOOP: formatter/regex allocated inside loop; hoist outside loop"
                    ));
                }
                if trimmed.contains("readFileSync(") || trimmed.contains("std::fs::read") {
                    findings.push(format!(
                        "{rel}:{line_no} PERF_SYNC_IO_IN_LOOP: synchronous file I/O inside loop; batch or cache"
                    ));
                }
            }
            if findings.len() >= 40 {
                return findings;
            }
        }
    }
    findings
}

/// Profile a command's baseline timing/noise and scan the workspace for hot-path anti-patterns.
#[must_use]
pub fn run_scan(
    cwd: &Path,
    cmd: Option<&str>,
    runs: usize,
    strictness: Strictness,
    timeout_secs: u64,
) -> EvidenceReceipt {
    let started = Instant::now();
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    let hotspots = scan_hotspots(cwd);
    evidence.push(EvidenceItem {
        kind: "static_hotspots".to_owned(),
        artifact: cwd.display().to_string(),
        blake3: None,
        summary: Some(format!("{} hot-path pattern(s) detected", hotspots.len())),
    });
    if hotspots.is_empty() {
        checks.push(CheckResult::pass("fast_static_hotspots"));
    } else {
        let mut c = CheckResult::pass("fast_static_hotspots");
        c.reason = Some(format!(
            "{} optimization candidate(s) found",
            hotspots.len()
        ));
        c.findings = hotspots;
        checks.push(c);
    }

    if let Some(shell_cmd) = cmd {
        let count = runs.clamp(1, 25);
        let mut cfg = SandboxConfig::new(cwd.to_path_buf());
        cfg.timeout = Duration::from_secs(timeout_secs);
        let mut timings_ms = Vec::with_capacity(count);
        let mut last_hash = None;
        let mut failed_err = None;

        for _ in 0..count {
            match run_sandboxed("sh", &["-c", shell_cmd], &cfg) {
                Ok(out) if out.exit_code == 0 => {
                    timings_ms.push(out.duration_ms);
                    last_hash = Some(hash_bytes(out.stdout.as_bytes()));
                }
                Ok(out) => {
                    failed_err = Some(format!("command exited {}: {}", out.exit_code, out.stderr));
                    break;
                }
                Err(err) => {
                    failed_err = Some(err.to_string());
                    break;
                }
            }
        }

        if let Some(err) = failed_err {
            checks.push(CheckResult::fail("fast_baseline_profile", err, Vec::new()));
        } else if !timings_ms.is_empty() {
            timings_ms.sort_unstable();
            let median = timings_ms[timings_ms.len() / 2];
            let min = timings_ms[0];
            let max = timings_ms[timings_ms.len() - 1];
            evidence.push(EvidenceItem {
                kind: "baseline_timing".to_owned(),
                artifact: shell_cmd.to_owned(),
                blake3: last_hash,
                summary: Some(format!(
                    "runs={count}, median_ms={median}, min_ms={min}, max_ms={max}"
                )),
            });
            checks.push(CheckResult::pass("fast_baseline_profile"));
        }
    }

    EvidenceReceipt::finalize(
        "aa.fast.scan",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: aa_lang::detect_lang(cwd).map(|l| l.as_str().to_owned()),
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}
