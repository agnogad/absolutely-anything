use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use aa_core::{CheckResult, EvidenceReceipt, Strictness, TargetInfo};

use crate::wrapper::detect_rustc_wrappers;
use crate::{Lang, detect_lang};

#[must_use]
pub fn run_audit(
    cwd: &Path,
    explicit_lang: Option<Lang>,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let lang = explicit_lang.or_else(|| detect_lang(cwd));
    let mut checks = Vec::new();
    let mut env_conflict = false;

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

            let findings = scan_rust_tree(cwd);
            if findings.is_empty() {
                checks.push(CheckResult::pass("rust_static_anti_patterns"));
            } else {
                checks.push(CheckResult::fail(
                    "rust_static_anti_patterns",
                    format!(
                        "{} anti-pattern finding(s) in production Rust code",
                        findings.len()
                    ),
                    findings,
                ));
            }
        }
        Some(Lang::Go) => {
            let findings = scan_go_tree(cwd);
            if findings.is_empty() {
                checks.push(CheckResult::pass("go_static_anti_patterns"));
            } else {
                checks.push(CheckResult::fail(
                    "go_static_anti_patterns",
                    format!("{} anti-pattern finding(s) in Go code", findings.len()),
                    findings,
                ));
            }
        }
        None => {
            checks.push(CheckResult::fail(
                "detect_language",
                "could not detect Rust (Cargo.toml) or Go (go.mod) project",
                Vec::new(),
            ));
        }
    }

    let target = Some(TargetInfo {
        path: cwd.display().to_string(),
        target_lang: lang.map(|l| l.as_str().to_owned()),
        content_blake3: None,
    });

    let receipt = EvidenceReceipt::finalize(
        "aa.lang.audit",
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

fn collect_files(root: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if path.is_dir() {
            if matches!(
                name_str.as_ref(),
                "target" | ".git" | "node_modules" | "vendor" | ".aa" | "tests"
            ) {
                continue;
            }
            collect_files(&path, ext, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some(ext) {
            out.push(path);
        }
    }
}

/// Strip quoted string literals and trailing `//` comments so static scans ignore docs/literals.
fn code_only(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    let mut in_string = false;

    while let Some(c) = chars.next() {
        if in_string {
            if c == '\\' {
                let _ = chars.next();
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
            continue;
        }
        if c == '/' && chars.peek() == Some(&'/') {
            break;
        }
        out.push(c);
    }
    out
}

pub(crate) fn scan_rust_tree(cwd: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect_files(cwd, "rs", &mut files);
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
        let lines: Vec<&str> = content.lines().collect();

        for (idx, raw_line) in lines.iter().enumerate() {
            let trimmed = raw_line.trim();
            // Stop scanning when inline unit tests module begins.
            if trimmed.starts_with("#[cfg(test)]") {
                break;
            }
            let code = code_only(raw_line);
            let line_no = idx + 1;

            if code.contains(".unwrap()") {
                findings.push(format!(
                    "{rel}:{line_no} PROD_UNWRAP: avoid .unwrap() in production code"
                ));
            }
            if code.contains(".expect(") {
                findings.push(format!(
                    "{rel}:{line_no} PROD_EXPECT: avoid .expect() in production code"
                ));
            }
            if code.contains("dbg!(") {
                findings.push(format!("{rel}:{line_no} DBG_MACRO: remove dbg!() macro"));
            }
            if code.contains("#[allow(") && !raw_line.contains("reason") {
                findings.push(format!(
                    "{rel}:{line_no} ALLOW_WITHOUT_REASON: add reason = \"...\" to #[allow(...)]"
                ));
            }
            if code.contains("unsafe {") {
                let has_safety = idx > 0 && lines[idx - 1].contains("SAFETY:");
                if !has_safety {
                    findings.push(format!("{rel}:{line_no} UNDOCUMENTED_UNSAFE: add `// SAFETY:` comment above unsafe block"));
                }
            }
        }
    }
    findings
}

pub(crate) fn scan_go_tree(cwd: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect_files(cwd, "go", &mut files);
    files.sort();

    let mut findings = Vec::new();
    for file in files {
        if file
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with("_test.go"))
        {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        // Skip `go generate` / `stringer` / protobuf generated Go files.
        let is_generated = content
            .lines()
            .take(6)
            .any(|l| l.contains("Code generated") && l.contains("DO NOT EDIT"));
        if is_generated {
            continue;
        }
        let rel = file
            .strip_prefix(cwd)
            .unwrap_or(&file)
            .display()
            .to_string();

        for (idx, raw_line) in content.lines().enumerate() {
            let code = code_only(raw_line);
            let line_no = idx + 1;
            let trimmed = code.trim_start();

            if trimmed.starts_with("_ = ")
                && !raw_line.contains("//")
                && !trimmed.starts_with("_ = x[")
            {
                findings.push(format!("{rel}:{line_no} GO_BLANK_ERR: avoid discarding error with `_ = ...` (or add explanatory `// ...` comment)"));
            }
            if code.contains("panic(") {
                findings.push(format!(
                    "{rel}:{line_no} GO_PANIC: avoid panic() in production Go code"
                ));
            }
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_only_strips_strings_and_comments() {
        assert_eq!(code_only("let s = \".unwrap()\"; // dbg!("), "let s = ; ");
    }
}
