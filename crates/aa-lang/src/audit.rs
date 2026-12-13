use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo};

use crate::audit_rules::scan_file_for_lang;
use crate::waive::{is_waived_by_project, load_project_waivers};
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
    let mut evidence = Vec::new();
    let mut env_conflict = false;

    match lang {
        Some(detected) => {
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

            let raw_findings = scan_lang_tree(cwd, detected);
            let waiver_store = load_project_waivers(cwd);
            let findings: Vec<String> = raw_findings
                .into_iter()
                .filter(|f| !is_waived_by_project(&waiver_store, f))
                .collect();
            let penalty = findings.len().saturating_mul(10).min(100);
            let score = 100_usize.saturating_sub(penalty);
            evidence.push(EvidenceItem {
                kind: "audit_score".to_owned(),
                artifact: detected.as_str().to_owned(),
                blake3: None,
                summary: Some(format!("score={score}/100, findings={}", findings.len())),
            });

            let check_name = format!("{}_static_anti_patterns", detected.as_str());
            if findings.is_empty() {
                checks.push(CheckResult::pass(check_name));
            } else {
                checks.push(CheckResult::fail(
                    check_name,
                    format!(
                        "{} anti-pattern finding(s) in {} code (score {score}/100)",
                        findings.len(),
                        detected.as_str()
                    ),
                    findings,
                ));
            }
        }
        None => {
            checks.push(CheckResult::fail(
                "detect_language",
                "could not detect project language; pass --lang <rust|go|python|typescript|javascript|cpp|java|kotlin|csharp|zig|ruby|php>",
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
        evidence,
        Vec::new(),
        strictness,
    );

    if env_conflict {
        receipt.with_env_conflict()
    } else {
        receipt
    }
}

fn is_test_file(name: &str) -> bool {
    name.ends_with("_test.go")
        || name.ends_with("_test.py")
        || name.starts_with("test_")
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.ends_with("Test.java")
        || name.ends_with("Test.kt")
        || name.ends_with("Tests.cs")
        || name.ends_with("_spec.rb")
        || name.ends_with("Test.php")
}

fn collect_files(root: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if path.is_dir() {
            if name_str.starts_with('.')
                || matches!(
                    name_str.as_ref(),
                    "target"
                        | "node_modules"
                        | "vendor"
                        | "tests"
                        | "test"
                        | "__tests__"
                        | "dist"
                        | "build"
                        | "bin"
                        | "obj"
                        | "__pycache__"
                        | "zig-out"
                )
            {
                continue;
            }
            collect_files(&path, exts, out);
        } else if !is_test_file(&name_str)
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| exts.contains(&e))
        {
            out.push(path);
        }
    }
}

pub(crate) fn scan_lang_tree(cwd: &Path, lang: Lang) -> Vec<String> {
    let mut files = Vec::new();
    collect_files(cwd, lang.extensions(), &mut files);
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
        scan_file_for_lang(lang, &rel, &content, &mut findings);
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit_rules::{CommentStyle, code_only};

    #[test]
    fn code_only_strips_strings_and_comments() {
        assert_eq!(
            code_only("let s = \".unwrap()\"; // dbg!(", CommentStyle::Slash),
            "let s = ; "
        );
        assert_eq!(
            code_only("x = 'eval()' # comment", CommentStyle::Hash),
            "x =  "
        );
    }

    #[test]
    fn scans_python_and_kotlin_and_zig_anti_patterns() {
        let mut py_f = Vec::new();
        scan_file_for_lang(
            Lang::Python,
            "a.py",
            "def f(x=[]):\n  try:\n    eval(x)\n  except:\n    pass\n",
            &mut py_f,
        );
        assert_eq!(py_f.len(), 3);

        let mut kt_f = Vec::new();
        scan_file_for_lang(Lang::Kotlin, "A.kt", "val x = y!!\n", &mut kt_f);
        assert_eq!(kt_f.len(), 1);

        let mut zig_f = Vec::new();
        scan_file_for_lang(
            Lang::Zig,
            "a.zig",
            "const x = foo() catch unreachable;\n",
            &mut zig_f,
        );
        assert_eq!(zig_f.len(), 1);
    }
}
