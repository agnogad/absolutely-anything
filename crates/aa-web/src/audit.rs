use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo};

use crate::contrast::{parse_hex_rgb, wcag_contrast_ratio};

fn collect_web_files(root: &Path, out: &mut Vec<PathBuf>) {
    if root.is_file() {
        out.push(root.to_path_buf());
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
                        | "build"
                        | "tests"
                        | "test"
                        | "__tests__"
                        | "__goldens__"
                        | "fixtures"
                        | "testdata"
                )
            {
                continue;
            }
            collect_web_files(&p, out);
        } else if !name_str.contains(".test.")
            && !name_str.contains(".spec.")
            && !name_str.contains(".stories.")
            && matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("html" | "css" | "tsx" | "jsx" | "vue" | "svelte")
            )
        {
            out.push(p);
        }
    }
}

/// Zero-runtime pure-Rust UI/UX, WCAG 2.2 accessibility, and anti-slop design gate.
#[must_use]
pub fn run_audit(target: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut files = Vec::new();
    collect_web_files(target, &mut files);
    files.sort();

    let mut slop_findings = Vec::new();
    let mut a11y_findings = Vec::new();

    let generic_phrases = [
        "revolutionize your workflow",
        "unlock the power of",
        "supercharge your productivity",
        "elevate your digital experience",
    ];

    for file in &files {
        let Ok(content) = fs::read_to_string(file) else {
            continue;
        };
        let rel = file
            .strip_prefix(target)
            .unwrap_or(file)
            .display()
            .to_string();
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let lower = content.to_ascii_lowercase();

        if ext == "html" {
            if lower.contains("<html") && !lower.contains("lang=") {
                a11y_findings.push(format!(
                    "{rel}: A11Y_HTML_NO_LANG: <html> missing lang attribute"
                ));
            }
            if lower.contains("<head")
                && !lower.contains("name=\"viewport\"")
                && !lower.contains("name='viewport'")
            {
                a11y_findings.push(format!(
                    "{rel}: A11Y_MISSING_VIEWPORT: missing responsive viewport meta tag"
                ));
            }
        }

        // Multi-line aware `<img ...>` alt attribute check (avoids JSX/HTML multi-line false positives).
        let mut search_from = 0_usize;
        while let Some(rel_pos) = lower[search_from..].find("<img") {
            let abs_start = search_from + rel_pos;
            let after_tag = &lower[abs_start + 4..];
            let next_ch = after_tag.chars().next();
            if next_ch.is_some_and(|c| c.is_ascii_whitespace() || c == '>' || c == '/') {
                let tag_end = lower[abs_start..]
                    .find('>')
                    .map_or(lower.len(), |end| abs_start + end + 1);
                let tag_slice = &lower[abs_start..tag_end];
                if !tag_slice.contains("alt=") {
                    let line_no = content[..abs_start].lines().count().max(1);
                    a11y_findings.push(format!(
                        "{rel}:{line_no} A11Y_IMG_NO_ALT: <img> missing alt attribute"
                    ));
                }
                search_from = tag_end;
            } else {
                search_from = abs_start + 4;
            }
        }

        for (idx, line) in content.lines().enumerate() {
            let line_no = idx + 1;
            let l = line.to_ascii_lowercase();

            if l.contains("<button></button>")
                || (l.contains("<button") && l.contains("></button>") && !l.contains("aria-label="))
            {
                a11y_findings.push(format!(
                    "{rel}:{line_no} A11Y_EMPTY_BUTTON: <button> has no text or aria-label"
                ));
            }
            if (l.contains("<h1") || l.contains("<h2") || l.contains("<button"))
                && (line.contains('🚀')
                    || line.contains('✨')
                    || line.contains('🔥')
                    || line.contains('⚡'))
            {
                slop_findings.push(format!(
                    "{rel}:{line_no} AI_SLOP_EMOJI_ICON: avoid emoji-as-UI-icon inside headings/buttons"
                ));
            }
            if (l.contains("outline: none")
                || l.contains("outline:none")
                || l.contains("outline: 0"))
                && !lower.contains("focus-visible")
            {
                a11y_findings.push(format!(
                    "{rel}:{line_no} OUTLINE_NONE_NO_FOCUS: removes focus outline without :focus-visible replacement"
                ));
            }
            if (l.contains("linear-gradient") || l.contains("box-shadow"))
                && (l.contains("#7c3aed") || l.contains("#8b5cf6") || l.contains("#a855f7"))
            {
                slop_findings.push(format!(
                    "{rel}:{line_no} AI_SLOP_PURPLE_GLOW: cliché purple/violet neon gradient or glow detected"
                ));
            }
            for phrase in generic_phrases {
                if l.contains(phrase) {
                    slop_findings.push(format!(
                        "{rel}:{line_no} AI_SLOP_GENERIC_COPY: generic AI placeholder copy `{phrase}`"
                    ));
                }
            }
        }
    }

    let mut checks = Vec::new();
    if files.is_empty() {
        checks.push(CheckResult::degraded(
            "web_scan_files",
            "no HTML/CSS/TSX/JSX/Vue/Svelte files found",
        ));
    } else {
        if a11y_findings.is_empty() {
            checks.push(CheckResult::pass("web_a11y_wcag_static"));
        } else {
            checks.push(CheckResult::fail(
                "web_a11y_wcag_static",
                format!("{} accessibility finding(s)", a11y_findings.len()),
                a11y_findings,
            ));
        }

        if slop_findings.is_empty() {
            checks.push(CheckResult::pass("web_anti_slop_design"));
        } else {
            checks.push(CheckResult::fail(
                "web_anti_slop_design",
                format!("{} anti-slop design finding(s)", slop_findings.len()),
                slop_findings,
            ));
        }
    }

    EvidenceReceipt::finalize(
        "aa.web.audit",
        started,
        Some(TargetInfo {
            path: target.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        Vec::new(),
        vec!["Static HTML/CSS/JSX audit only; pair with live browser checks for computed layout and contrast.".to_owned()],
        strictness,
    )
}

/// Extract CSS custom property tokens and verify WCAG AA contrast (>= 4.5:1) between `--bg` and `--fg`.
#[must_use]
pub fn run_tokens(target: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut files = Vec::new();
    collect_web_files(target, &mut files);

    let mut tokens: BTreeMap<String, String> = BTreeMap::new();
    for file in &files {
        if file.extension().and_then(|e| e.to_str()) != Some("css") {
            continue;
        }
        let Ok(content) = fs::read_to_string(file) else {
            continue;
        };
        for line in content.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("--")
                && let Some((k, v)) = rest.split_once(':')
            {
                let key = format!("--{}", k.trim());
                let val = v.trim().trim_end_matches(';').trim().to_owned();
                tokens.insert(key, val);
            }
        }
    }

    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    for (k, v) in &tokens {
        evidence.push(EvidenceItem {
            kind: "css_token".to_owned(),
            artifact: k.clone(),
            blake3: None,
            summary: Some(v.clone()),
        });
    }

    if tokens.is_empty() {
        checks.push(CheckResult::degraded(
            "web_design_tokens",
            "no CSS custom properties (--token) found",
        ));
    } else {
        checks.push(CheckResult::pass("web_design_tokens"));
        let bg_keys = [
            "--bg",
            "--background",
            "--ground",
            "--surface",
            "--color-bg",
            "--paper",
        ];
        let fg_keys = [
            "--fg",
            "--foreground",
            "--ink",
            "--text",
            "--color-fg",
            "--color-text",
        ];
        let bg_entry = bg_keys.iter().find_map(|k| tokens.get(*k).map(|v| (*k, v)));
        let fg_entry = fg_keys.iter().find_map(|k| tokens.get(*k).map(|v| (*k, v)));
        if let (Some((bg_k, bg)), Some((fg_k, fg))) = (bg_entry, fg_entry)
            && let (Some(bg_rgb), Some(fg_rgb)) = (parse_hex_rgb(bg), parse_hex_rgb(fg))
        {
            let ratio = wcag_contrast_ratio(fg_rgb, bg_rgb);
            evidence.push(EvidenceItem {
                kind: "wcag_contrast".to_owned(),
                artifact: format!("{fg_k} on {bg_k}"),
                blake3: None,
                summary: Some(format!("{fg} on {bg} => {ratio:.2}:1")),
            });
            if ratio >= 4.5 {
                checks.push(CheckResult::pass("web_wcag_aa_contrast"));
            } else {
                checks.push(CheckResult::fail(
                    "web_wcag_aa_contrast",
                    format!(
                        "{fg_k} ({fg}) on {bg_k} ({bg}) contrast is {ratio:.2}:1 (< 4.5:1 WCAG AA)"
                    ),
                    Vec::new(),
                ));
            }
        }
    }

    EvidenceReceipt::finalize(
        "aa.web.tokens",
        started,
        Some(TargetInfo {
            path: target.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_catches_purple_slop_and_missing_alt() {
        let dir = std::env::temp_dir().join(format!("aa-web-audit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("index.html"),
            "<html><body><img src='a.png'><p>Revolutionize your workflow</p></body></html>",
        )
        .unwrap();
        fs::write(
            dir.join("style.css"),
            ".hero { background: linear-gradient(90deg, #7c3aed, #8b5cf6); }\n",
        )
        .unwrap();

        let receipt = run_audit(&dir, Strictness::Normal);
        assert_eq!(receipt.exit_code, 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
