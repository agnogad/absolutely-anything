use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo};

const DEFAULT_ALLOWED: &[&str] = &[
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Unlicense",
    "0BSD",
    "CC0-1.0",
    "Zlib",
    "MIT OR Apache-2.0",
    "Apache-2.0 OR MIT",
];

/// Pure-Rust license compliance gate across Cargo.toml, package.json, and LICENSE files.
#[must_use]
pub fn run_license(
    root: &Path,
    allow_csv: Option<&str>,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let allowed: Vec<String> = match allow_csv {
        Some(csv) => csv
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        None => DEFAULT_ALLOWED.iter().map(|s| (*s).to_string()).collect(),
    };

    let mut detected = Vec::new();
    let mut violations = Vec::new();

    // 1. Cargo.toml
    if let Ok(text) = fs::read_to_string(root.join("Cargo.toml"))
        && let Ok(val) = toml::from_str::<toml::Value>(&text)
    {
        let lic = val
            .get("package")
            .and_then(|p| p.get("license"))
            .and_then(toml::Value::as_str)
            .or_else(|| {
                val.get("workspace")
                    .and_then(|w| w.get("package"))
                    .and_then(|p| p.get("license"))
                    .and_then(toml::Value::as_str)
            });
        if let Some(l) = lic {
            detected.push(format!("Cargo.toml: {l}"));
            if !is_allowed(l, &allowed) {
                violations.push(format!("Cargo.toml: license `{l}` is not in allowlist"));
            }
        }
    }

    // 2. package.json
    if let Ok(text) = fs::read_to_string(root.join("package.json"))
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(l) = val.get("license").and_then(serde_json::Value::as_str)
    {
        detected.push(format!("package.json: {l}"));
        if !is_allowed(l, &allowed) {
            violations.push(format!("package.json: license `{l}` is not in allowlist"));
        }
    }

    // 3. LICENSE file presence
    let has_license_file = [
        "LICENSE",
        "LICENSE.md",
        "LICENSE.txt",
        "LICENSE-MIT",
        "LICENSE-APACHE",
    ]
    .iter()
    .any(|f| root.join(f).is_file());

    let mut checks = Vec::new();
    if has_license_file {
        checks.push(CheckResult::pass("license_file_present"));
    } else {
        checks.push(CheckResult::fail(
            "license_file_present",
            "no LICENSE file found at repository root",
            vec!["LICENSE: missing repository license file".to_string()],
        ));
    }

    if detected.is_empty() {
        checks.push(CheckResult::degraded(
            "license_manifest_spdx",
            "no SPDX license field declared in Cargo.toml or package.json",
        ));
    } else if violations.is_empty() {
        checks.push(CheckResult::pass("license_manifest_spdx"));
    } else {
        checks.push(CheckResult::fail(
            "license_manifest_spdx",
            format!("{} license policy violation(s)", violations.len()),
            violations,
        ));
    }

    let evidence = vec![EvidenceItem {
        kind: "license_summary".to_string(),
        artifact: root.display().to_string(),
        blake3: None,
        summary: Some(format!(
            "detected=[{}], license_file={has_license_file}",
            detected.join(", ")
        )),
    }];

    EvidenceReceipt::finalize(
        "aa.sec.license",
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

fn is_allowed(lic: &str, allowed: &[String]) -> bool {
    allowed.iter().any(|a| a.eq_ignore_ascii_case(lic.trim()))
}
