use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;

use crate::error::CoreError;
use crate::receipt::{
    CheckResult, CheckStatus, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo,
};

#[derive(Debug, Clone, Serialize)]
pub struct ReceiptDiffSummary {
    pub regressed: Vec<String>,
    pub fixed: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// Save an `EvidenceReceipt` to `.aa/receipts/<tool_slug>-latest.json`.
pub fn save_receipt(cwd: &Path, receipt: &EvidenceReceipt) -> Result<PathBuf, CoreError> {
    let dir = cwd.join(".aa").join("receipts");
    fs::create_dir_all(&dir).map_err(|source| CoreError::IoPath {
        path: dir.clone(),
        source,
    })?;
    let slug = receipt.tool.replace('.', "-");
    let path = dir.join(format!("{slug}-latest.json"));
    let json = receipt.to_json_pretty()?;
    fs::write(&path, json).map_err(|source| CoreError::IoPath {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

pub fn load_receipt(path: &Path) -> Result<EvidenceReceipt, CoreError> {
    let raw = fs::read_to_string(path).map_err(|source| CoreError::IoPath {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(serde_json::from_str(&raw)?)
}

fn status_rank(s: CheckStatus) -> u8 {
    match s {
        CheckStatus::Pass => 2,
        CheckStatus::Degraded => 1,
        CheckStatus::Fail => 0,
    }
}

/// Compare two `EvidenceReceipt` snapshots and flag any regression (`pass -> degraded|fail` or `degraded -> fail`) with exit code 2.
#[must_use]
pub fn diff_receipts(base_path: &Path, head_path: &Path) -> EvidenceReceipt {
    let started = Instant::now();
    let base = match load_receipt(base_path) {
        Ok(r) => r,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.inspect.diff",
                started,
                None,
                vec![CheckResult::fail("load_base", err.to_string(), Vec::new())],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            )
            .with_env_conflict();
        }
    };
    let head = match load_receipt(head_path) {
        Ok(r) => r,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.inspect.diff",
                started,
                None,
                vec![CheckResult::fail("load_head", err.to_string(), Vec::new())],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            )
            .with_env_conflict();
        }
    };

    let base_map: BTreeMap<&str, CheckStatus> = base
        .checks
        .iter()
        .map(|c| (c.name.as_str(), c.status))
        .collect();
    let head_map: BTreeMap<&str, CheckStatus> = head
        .checks
        .iter()
        .map(|c| (c.name.as_str(), c.status))
        .collect();

    let mut regressed = Vec::new();
    let mut fixed = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();

    for (name, &head_st) in &head_map {
        match base_map.get(name) {
            Some(&base_st) => {
                if status_rank(head_st) < status_rank(base_st) {
                    regressed.push(format!("{name}: {base_st:?} -> {head_st:?}"));
                } else if status_rank(head_st) > status_rank(base_st) {
                    fixed.push(format!("{name}: {base_st:?} -> {head_st:?}"));
                }
            }
            None => added.push((*name).to_owned()),
        }
    }
    for name in base_map.keys() {
        if !head_map.contains_key(name) {
            removed.push((*name).to_owned());
        }
    }

    let summary = ReceiptDiffSummary {
        regressed: regressed.clone(),
        fixed,
        added,
        removed,
    };
    let summary_json = serde_json::to_string(&summary).unwrap_or_default();
    let has_regression = !regressed.is_empty();

    let check = if has_regression {
        CheckResult::fail(
            "receipt_regression_check",
            format!("{} check regression(s) detected", regressed.len()),
            regressed,
        )
    } else {
        CheckResult::pass("receipt_regression_check")
    };

    let receipt = EvidenceReceipt::finalize(
        "aa.inspect.diff",
        started,
        Some(TargetInfo {
            path: format!("{} -> {}", base_path.display(), head_path.display()),
            target_lang: None,
            content_blake3: None,
        }),
        vec![check],
        vec![EvidenceItem {
            kind: "receipt_diff".to_owned(),
            artifact: head_path.display().to_string(),
            blake3: None,
            summary: Some(summary_json),
        }],
        Vec::new(),
        Strictness::Normal,
    );

    if has_regression {
        receipt.with_env_conflict()
    } else {
        receipt
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_receipts_catches_regression_with_exit_2() {
        let dir = std::env::temp_dir().join(format!("aa-diff-receipt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let base = EvidenceReceipt::finalize(
            "aa.lang.gate",
            Instant::now(),
            None,
            vec![CheckResult::pass("clippy"), CheckResult::pass("test")],
            Vec::new(),
            Vec::new(),
            Strictness::Normal,
        );
        let head = EvidenceReceipt::finalize(
            "aa.lang.gate",
            Instant::now(),
            None,
            vec![
                CheckResult::pass("clippy"),
                CheckResult::fail("test", "1 failed", Vec::new()),
            ],
            Vec::new(),
            Vec::new(),
            Strictness::Normal,
        );

        let b_path = dir.join("base.json");
        let h_path = dir.join("head.json");
        fs::write(&b_path, base.to_json_pretty().unwrap()).unwrap();
        fs::write(&h_path, head.to_json_pretty().unwrap()).unwrap();

        let diff = diff_receipts(&b_path, &h_path);
        assert_eq!(diff.exit_code, 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
