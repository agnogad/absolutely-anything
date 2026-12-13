use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaiverEntry {
    pub rule: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct WaiverStore {
    pub waivers: Vec<WaiverEntry>,
}

fn waivers_path(cwd: &Path) -> std::path::PathBuf {
    cwd.join(".aa").join("waivers.json")
}

#[must_use]
pub fn load_project_waivers(cwd: &Path) -> WaiverStore {
    let path = waivers_path(cwd);
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

#[must_use]
pub fn is_waived_by_project(store: &WaiverStore, finding: &str) -> bool {
    store.waivers.iter().any(|w| {
        let rule_matches = finding.contains(&w.rule);
        let file_matches = w.file.as_deref().is_none_or(|f| finding.starts_with(f));
        rule_matches && file_matches
    })
}

/// Record a justified project-level rule waiver in `.aa/waivers.json` (rejects trivial/empty reasons).
#[must_use]
pub fn run_waive(cwd: &Path, rule: &str, reason: &str, file: Option<&str>) -> EvidenceReceipt {
    let started = Instant::now();
    let trimmed_reason = reason.trim();
    let lower = trimmed_reason.to_ascii_lowercase();

    if trimmed_reason.len() < 12
        || matches!(
            lower.as_str(),
            "todo" | "fix" | "ignore" | "skip" | "ok" | "temp"
        )
    {
        return EvidenceReceipt::finalize(
            "aa.lang.waive",
            started,
            None,
            vec![CheckResult::fail(
                "waiver_reason_quality",
                "TRIVIAL_WAIVER_REASON: waiver reason must be at least 12 characters explaining why the rule does not apply",
                Vec::new(),
            )],
            Vec::new(),
            Vec::new(),
            Strictness::Normal,
        );
    }

    let mut store = load_project_waivers(cwd);
    store.waivers.push(WaiverEntry {
        rule: rule.trim().to_owned(),
        reason: trimmed_reason.to_owned(),
        file: file.map(str::to_owned),
    });

    let path = waivers_path(cwd);
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    match serde_json::to_string_pretty(&store) {
        Ok(raw) => {
            let write_res = path
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::write(&path, &raw));
            match write_res {
                Ok(()) => {
                    checks.push(CheckResult::pass("record_waiver"));
                    evidence.push(EvidenceItem {
                        kind: "waiver_store".to_owned(),
                        artifact: path.display().to_string(),
                        blake3: Some(hash_bytes(raw.as_bytes())),
                        summary: Some(format!("waived {rule} ({} total)", store.waivers.len())),
                    });
                }
                Err(err) => checks.push(CheckResult::fail(
                    "record_waiver",
                    err.to_string(),
                    Vec::new(),
                )),
            }
        }
        Err(err) => checks.push(CheckResult::fail(
            "serialize_waivers",
            err.to_string(),
            Vec::new(),
        )),
    }

    EvidenceReceipt::finalize(
        "aa.lang.waive",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_trivial_waiver_and_persists_valid_one() {
        let dir = std::env::temp_dir().join(format!("aa-waive-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let bad = run_waive(&dir, "PROD_UNWRAP", "todo", None);
        assert_eq!(bad.exit_code, 1);

        let good = run_waive(
            &dir,
            "PROD_UNWRAP",
            "validated regex literal compiled once at startup",
            Some("src/parser.rs"),
        );
        assert_eq!(good.exit_code, 0);
        let loaded = load_project_waivers(&dir);
        assert!(is_waived_by_project(
            &loaded,
            "src/parser.rs:12 PROD_UNWRAP: avoid .unwrap()"
        ));

        let _ = fs::remove_dir_all(&dir);
    }
}
