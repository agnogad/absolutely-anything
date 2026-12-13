use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;
use serde::Serialize;

use crate::lang_registry::{
    LanguageProfile, SyntaxFamily, detect_language_from_path, normalize_lang_id,
};

#[derive(Debug, Clone, Serialize)]
pub struct PortCandidate {
    pub path: String,
    pub source_lang: String,
    pub lines: usize,
    pub functions: usize,
    pub complexity: usize,
    pub io_risk: usize,
    pub score: usize,
    pub parse_errors: usize,
}

fn collect_source_files(
    root: &Path,
    lang_filter: Option<&str>,
    out: &mut Vec<(PathBuf, &'static LanguageProfile)>,
) {
    if root.is_file() {
        if let Some(profile) = detect_language_from_path(root)
            && lang_filter.is_none_or(|f| f == profile.id)
        {
            out.push((root.to_path_buf(), profile));
        }
        return;
    }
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
                        | "__pycache__"
                        | "vendor"
                        | "build"
                        | "tests"
                        | "test"
                        | "__tests__"
                        | "testdata"
                        | "fixtures"
                )
            {
                continue;
            }
            collect_source_files(&p, lang_filter, out);
        } else if !is_test_filename(&name_str)
            && let Some(profile) = detect_language_from_path(&p)
            && lang_filter.is_none_or(|f| f == profile.id)
        {
            out.push((p, profile));
        }
    }
}

fn is_test_filename(name: &str) -> bool {
    name.ends_with("_test.go")
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || name.ends_with(".min.js")
        || name.ends_with(".min.mjs")
        || name.ends_with(".bundle.js")
        || name.ends_with(".d.ts")
}

fn analyze_file(
    rel: String,
    path: &Path,
    profile: &LanguageProfile,
    content: &str,
) -> PortCandidate {
    let parse_errors = if profile.syntax == SyntaxFamily::JsTs {
        let allocator = Allocator::default();
        let source_type = SourceType::from_path(path).unwrap_or_default();
        Parser::new(&allocator, content, source_type)
            .parse()
            .diagnostics
            .len()
    } else {
        0
    };

    let mut functions = 0_usize;
    let mut complexity = 1_usize;
    let mut io_risk = 0_usize;

    let fn_markers: &[&str] = match profile.syntax {
        SyntaxFamily::JsTs => &["function ", "=>"],
        SyntaxFamily::Brace => &[
            "fn ",
            "func ",
            "function ",
            "def ",
            "void ",
            "int ",
            "pub fn ",
        ],
        SyntaxFamily::Indent => &["def ", "async def ", "proc "],
        SyntaxFamily::KeywordBlock => &["def ", "defp ", "function ", "() {"],
        SyntaxFamily::Functional => &["let ", " :: "],
    };

    let branch_markers: &[&str] = match profile.syntax {
        SyntaxFamily::Indent => &[
            "if ", "elif ", "for ", "while ", "except ", " and ", " or ", "match ",
        ],
        SyntaxFamily::Functional => &["if ", "case ", "match ", "| "],
        _ => &[
            "if ", "if(", "for ", "for(", "while ", "while(", "switch ", "match ", "catch ", "&&",
            "||",
        ],
    };

    let io_markers = [
        "fetch(",
        "fs.",
        "readFile",
        "writeFile",
        "child_process",
        "http.",
        "net.",
        "open(",
        "subprocess.",
        "requests.",
        "socket.",
        "std::fs",
        "std::net",
        "os.Open",
        "exec.Command",
        "fopen(",
        "system(",
        "curl",
        "IO.",
        "File.",
    ];

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with('#')
            || trimmed.starts_with("--")
        {
            continue;
        }
        if fn_markers.iter().any(|m| trimmed.contains(m)) {
            functions += 1;
        }
        for kw in branch_markers {
            if trimmed.contains(kw) {
                complexity += 1;
            }
        }
        for io in io_markers {
            if trimmed.contains(io) {
                io_risk += 2;
            }
        }
    }

    let lines = content.lines().count();
    let score = complexity.saturating_mul(3) + functions.saturating_mul(2) + (lines / 10);

    PortCandidate {
        path: rel,
        source_lang: profile.id.to_owned(),
        lines,
        functions,
        complexity,
        io_risk,
        score,
        parse_errors,
    }
}

/// Analyze any supported programming language to rank differential porting candidates (zero LLM calls).
#[must_use]
pub fn run_analyze(
    target: &Path,
    from_lang: Option<&str>,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let normalized_filter = from_lang.map(normalize_lang_id);
    let mut files = Vec::new();
    collect_source_files(target, normalized_filter.as_deref(), &mut files);
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut candidates = Vec::new();
    for (file, profile) in &files {
        let Ok(meta) = fs::metadata(file) else {
            continue;
        };
        if meta.len() > 512 * 1024 {
            continue;
        }
        let Ok(content) = fs::read_to_string(file) else {
            continue;
        };
        let rel = file
            .strip_prefix(target)
            .unwrap_or(file)
            .display()
            .to_string();
        candidates.push(analyze_file(rel, file, profile, &content));
    }

    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));

    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    if candidates.is_empty() {
        checks.push(CheckResult::degraded(
            "port_analyze",
            "no recognized source files found in target path",
        ));
    } else {
        checks.push(CheckResult::pass("port_analyze"));
        for cand in candidates.iter().take(25) {
            let summary = serde_json::to_string(cand).unwrap_or_default();
            evidence.push(EvidenceItem {
                kind: "port_candidate".to_owned(),
                artifact: cand.path.clone(),
                blake3: Some(hash_bytes(summary.as_bytes())),
                summary: Some(summary),
            });
        }
    }

    EvidenceReceipt::finalize(
        "aa.port.analyze",
        started,
        Some(TargetInfo {
            path: target.display().to_string(),
            target_lang: normalized_filter,
            content_blake3: None,
        }),
        checks,
        evidence,
        vec!["Static AST/structural complexity ranking across 22 built-in languages; runtime hot paths require profiling.".to_owned()],
        strictness,
    )
}
