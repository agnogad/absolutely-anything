use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo};

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".aa",
    "target",
    "node_modules",
    "dist",
    "build",
    "vendor",
    ".venv",
    "__pycache__",
    "promo",
];
const SOURCE_EXTS: &[&str] = &[
    "rs", "go", "py", "ts", "tsx", "js", "jsx", "c", "cc", "cpp", "h", "hpp", "java", "kt", "cs",
    "zig", "rb", "php",
];

#[derive(Debug, Clone, Copy)]
pub struct ComplexityThresholds {
    pub max_file_loc: usize,
    pub max_nesting_depth: usize,
}

impl Default for ComplexityThresholds {
    fn default() -> Self {
        Self {
            max_file_loc: 800,
            max_nesting_depth: 10,
        }
    }
}

/// Pure-Rust polyglot file LOC and nesting depth maintainability gate.
#[must_use]
pub fn run_complexity(
    root: &Path,
    thresholds: ComplexityThresholds,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let mut findings = Vec::new();
    let mut files_scanned = 0usize;
    let mut total_loc = 0usize;
    let mut max_seen_loc = 0usize;

    scan_dir(
        root,
        root,
        thresholds,
        &mut files_scanned,
        &mut total_loc,
        &mut max_seen_loc,
        &mut findings,
    );

    let mut checks = Vec::new();
    if findings.is_empty() {
        checks.push(CheckResult::pass("arch_complexity_gate"));
    } else {
        checks.push(CheckResult::fail(
            "arch_complexity_gate",
            format!("{} complexity threshold violation(s)", findings.len()),
            findings,
        ));
    }

    let evidence = vec![EvidenceItem {
        kind: "complexity_summary".to_string(),
        artifact: root.display().to_string(),
        blake3: None,
        summary: Some(format!(
            "files={files_scanned}, total_loc={total_loc}, max_file_loc={max_seen_loc}, limits=(loc<={}, depth<={})",
            thresholds.max_file_loc, thresholds.max_nesting_depth
        )),
    }];

    EvidenceReceipt::finalize(
        "aa.arch.complexity",
        started,
        Some(TargetInfo {
            path: root.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}

fn scan_dir(
    root: &Path,
    dir: &Path,
    thresholds: ComplexityThresholds,
    files_scanned: &mut usize,
    total_loc: &mut usize,
    max_seen_loc: &mut usize,
    findings: &mut Vec<String>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();

    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.is_dir() {
            if !SKIP_DIRS.contains(&name) && !name.starts_with('.') {
                scan_dir(
                    root,
                    &path,
                    thresholds,
                    files_scanned,
                    total_loc,
                    max_seen_loc,
                    findings,
                );
            }
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if !SOURCE_EXTS.contains(&ext) {
            continue;
        }
        // Skip test files from strict LOC ceilings.
        if name.contains(".test.") || name.contains(".spec.") || name.ends_with("_test.go") {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        *files_scanned += 1;
        let loc = content.lines().count();
        *total_loc += loc;
        if loc > *max_seen_loc {
            *max_seen_loc = loc;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();

        if loc > thresholds.max_file_loc {
            findings.push(format!(
                "{rel}:1: [ARCH_LARGE_FILE] {loc} lines exceeds ceiling of {}",
                thresholds.max_file_loc
            ));
        }

        let (peak_depth, peak_line) = measure_brace_nesting(&content);
        if peak_depth > thresholds.max_nesting_depth {
            findings.push(format!(
                "{rel}:{peak_line}: [ARCH_DEEP_NESTING] nesting depth {peak_depth} exceeds limit {}",
                thresholds.max_nesting_depth
            ));
        }
    }
}

fn measure_brace_nesting(content: &str) -> (usize, usize) {
    let mut depth = 0usize;
    let mut peak = 0usize;
    let mut peak_line = 1usize;
    let mut in_raw_str = false;

    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if in_raw_str {
            if trimmed.contains("\"#") {
                in_raw_str = false;
            }
            continue;
        }
        if trimmed.contains("r#\"") && !trimmed.contains("\"#") {
            in_raw_str = true;
            continue;
        }
        if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('*') {
            continue;
        }
        let mut in_str = false;
        let mut prev = '\0';
        for ch in trimmed.chars() {
            if ch == '"' && prev != '\\' {
                in_str = !in_str;
            } else if !in_str {
                if ch == '{' {
                    depth += 1;
                    if depth > peak {
                        peak = depth;
                        peak_line = idx + 1;
                    }
                } else if ch == '}' {
                    depth = depth.saturating_sub(1);
                }
            }
            prev = ch;
        }
    }
    (peak, peak_line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_deep_brace_nesting() {
        let code = "fn f() {\n if a {\n if b {\n if c {\n if d {\n x();\n }\n }\n }\n }\n}\n";
        let (peak, line) = measure_brace_nesting(code);
        assert_eq!(peak, 5);
        assert_eq!(line, 5);
    }
}
