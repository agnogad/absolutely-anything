use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo};

use crate::{Lang, detect_lang};

/// Audit project dependencies and lockfiles for bloat, unpinned versions, `openssl-sys`, or local `replace` directives.
#[must_use]
pub fn run_deps(
    cwd: &Path,
    explicit_lang: Option<Lang>,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let lang = explicit_lang.or_else(|| detect_lang(cwd));
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    match lang {
        Some(Lang::Rust) => audit_rust_lock(cwd, &mut checks, &mut evidence),
        Some(Lang::Go) => audit_go_mod(cwd, &mut checks, &mut evidence),
        Some(Lang::TypeScript | Lang::JavaScript) => {
            audit_package_json(cwd, &mut checks, &mut evidence)
        }
        Some(Lang::Python) => audit_python_deps(cwd, &mut checks, &mut evidence),
        Some(other) => {
            checks.push(CheckResult::degraded(
                "deps_audit",
                format!("lockfile audit not yet specialized for {}", other.as_str()),
            ));
        }
        None => {
            checks.push(CheckResult::fail(
                "detect_language",
                "could not detect project language for dependency audit",
                Vec::new(),
            ));
        }
    }

    EvidenceReceipt::finalize(
        "aa.lang.deps",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: lang.map(|l| l.as_str().to_owned()),
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}

fn audit_rust_lock(cwd: &Path, checks: &mut Vec<CheckResult>, evidence: &mut Vec<EvidenceItem>) {
    let lock_path = cwd.join("Cargo.lock");
    let Ok(raw) = fs::read_to_string(&lock_path) else {
        checks.push(CheckResult::degraded(
            "cargo_lock_audit",
            "Cargo.lock not found; run `cargo generate-lockfile` first",
        ));
        return;
    };

    let mut versions: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current_name: Option<String> = None;

    for line in raw.lines() {
        let t = line.trim();
        if t == "[[package]]" {
            current_name = None;
        } else if let Some(rest) = t.strip_prefix("name = \"")
            && let Some(name) = rest.strip_suffix('"')
        {
            current_name = Some(name.to_owned());
        } else if let Some(rest) = t.strip_prefix("version = \"")
            && let Some(ver) = rest.strip_suffix('"')
            && let Some(name) = current_name.take()
        {
            versions.entry(name).or_default().push(ver.to_owned());
        }
    }

    let duplicates: Vec<String> = versions
        .iter()
        .filter(|(_, vers)| vers.len() > 1)
        .map(|(k, vers)| format!("{k}: {}", vers.join(", ")))
        .collect();

    evidence.push(EvidenceItem {
        kind: "rust_lock_summary".to_owned(),
        artifact: "Cargo.lock".to_owned(),
        blake3: None,
        summary: Some(format!(
            "unique_crates={}, duplicate_crates={}",
            versions.len(),
            duplicates.len()
        )),
    });

    if versions.contains_key("openssl-sys") {
        checks.push(CheckResult::degraded(
            "rust_openssl_sys",
            "openssl-sys detected in Cargo.lock; prefer pure-Rust rustls for clean cross-compilation",
        ));
    } else {
        checks.push(CheckResult::pass("rust_openssl_sys"));
    }

    if duplicates.is_empty() {
        checks.push(CheckResult::pass("rust_duplicate_crates"));
    } else {
        let mut c = CheckResult::pass("rust_duplicate_crates");
        c.reason = Some(format!(
            "{} crate(s) have multiple versions in Cargo.lock",
            duplicates.len()
        ));
        c.findings = duplicates.into_iter().take(15).collect();
        checks.push(c);
    }
}

fn audit_go_mod(cwd: &Path, checks: &mut Vec<CheckResult>, evidence: &mut Vec<EvidenceItem>) {
    let mod_path = cwd.join("go.mod");
    let Ok(raw) = fs::read_to_string(&mod_path) else {
        checks.push(CheckResult::fail(
            "go_mod_read",
            "go.mod not found",
            Vec::new(),
        ));
        return;
    };
    let mut local_replaces = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let t = line.trim();
        if t.starts_with("replace ")
            && (t.contains("=> ./") || t.contains("=> ../") || t.contains("=> /"))
        {
            local_replaces.push(format!("go.mod:{}: local replace directive `{t}`", idx + 1));
        }
    }
    evidence.push(EvidenceItem {
        kind: "go_mod_summary".to_owned(),
        artifact: "go.mod".to_owned(),
        blake3: None,
        summary: Some(format!("local_replace_directives={}", local_replaces.len())),
    });
    if local_replaces.is_empty() {
        checks.push(CheckResult::pass("go_mod_local_replace"));
    } else {
        checks.push(CheckResult::fail(
            "go_mod_local_replace",
            "local filesystem replace directive breaks reproducible builds",
            local_replaces,
        ));
    }
}

fn audit_package_json(cwd: &Path, checks: &mut Vec<CheckResult>, evidence: &mut Vec<EvidenceItem>) {
    let pkg_path = cwd.join("package.json");
    let Ok(raw) = fs::read_to_string(&pkg_path) else {
        checks.push(CheckResult::fail(
            "package_json_read",
            "package.json not found",
            Vec::new(),
        ));
        return;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        checks.push(CheckResult::fail(
            "package_json_parse",
            "invalid package.json",
            Vec::new(),
        ));
        return;
    };
    let mut wildcards = Vec::new();
    let mut total = 0_usize;
    for section in ["dependencies", "devDependencies"] {
        if let Some(map) = val.get(section).and_then(serde_json::Value::as_object) {
            total += map.len();
            for (k, v) in map {
                if v.as_str()
                    .is_some_and(|s| s.trim() == "*" || s.trim() == "latest")
                {
                    wildcards.push(format!("{section}.{k}: unpinned version `{v}`"));
                }
            }
        }
    }
    evidence.push(EvidenceItem {
        kind: "js_deps_summary".to_owned(),
        artifact: "package.json".to_owned(),
        blake3: None,
        summary: Some(format!(
            "declared_deps={total}, wildcards={}",
            wildcards.len()
        )),
    });
    if wildcards.is_empty() {
        checks.push(CheckResult::pass("js_wildcard_deps"));
    } else {
        checks.push(CheckResult::fail(
            "js_wildcard_deps",
            "unpinned wildcard/* or latest dependencies found",
            wildcards,
        ));
    }
}

fn audit_python_deps(cwd: &Path, checks: &mut Vec<CheckResult>, evidence: &mut Vec<EvidenceItem>) {
    let req_path = cwd.join("requirements.txt");
    let Ok(raw) = fs::read_to_string(&req_path) else {
        checks.push(CheckResult::pass("python_deps_check"));
        return;
    };
    let mut unpinned = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with('-') {
            continue;
        }
        if !t.contains("==") && !t.contains(">=") && !t.contains("~=") {
            unpinned.push(format!(
                "requirements.txt:{}: unpinned package `{t}`",
                idx + 1
            ));
        }
    }
    evidence.push(EvidenceItem {
        kind: "py_deps_summary".to_owned(),
        artifact: "requirements.txt".to_owned(),
        blake3: None,
        summary: Some(format!("unpinned={}", unpinned.len())),
    });
    if unpinned.is_empty() {
        checks.push(CheckResult::pass("python_pinned_deps"));
    } else {
        checks.push(CheckResult::fail(
            "python_pinned_deps",
            format!(
                "{} unpinned dependency(ies) in requirements.txt",
                unpinned.len()
            ),
            unpinned,
        ));
    }
}
