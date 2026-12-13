use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

pub const SCHEMA_VERSION: &str = "1.0";

/// Deterministic process exit codes shared across all `aa` commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ExitCode {
    /// All required checks passed with zero unreviewed diffs.
    Pass = 0,
    /// Verification failed (lint, test, diff, exposure, or runtime error).
    Fail = 1,
    /// Environment or config conflict (e.g. stacked `RUSTC_WRAPPER`).
    EnvConflict = 2,
    /// Checks passed with degraded optional gates while `--strict` was active.
    DegradedStrict = 3,
}

impl ExitCode {
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

/// Whether missing optional tools should fail the gate with exit code 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strictness {
    Normal,
    Strict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Pass,
    Fail,
    Degraded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetInfo {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_lang: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_blake3: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckResult {
    pub name: String,
    pub status: CheckStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub findings: Vec<String>,
}

impl CheckResult {
    #[must_use]
    pub fn pass(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status: CheckStatus::Pass,
            reason: None,
            matched: None,
            total: None,
            findings: Vec::new(),
        }
    }

    #[must_use]
    pub fn fail(name: impl Into<String>, reason: impl Into<String>, findings: Vec<String>) -> Self {
        Self {
            name: name.into(),
            status: CheckStatus::Fail,
            reason: Some(reason.into()),
            matched: None,
            total: None,
            findings,
        }
    }

    #[must_use]
    pub fn degraded(name: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status: CheckStatus::Degraded,
            reason: Some(reason.into()),
            matched: None,
            total: None,
            findings: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceItem {
    pub kind: String,
    pub artifact: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceReceipt {
    pub schema_version: String,
    pub tool: String,
    pub status: CheckStatus,
    pub exit_code: u8,
    pub duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<TargetInfo>,
    pub checks: Vec<CheckResult>,
    #[serde(default)]
    pub evidence: Vec<EvidenceItem>,
    #[serde(default)]
    pub limitations: Vec<String>,
}

impl EvidenceReceipt {
    /// Compute final status and exit code from accumulated checks.
    #[must_use]
    pub fn finalize(
        tool: impl Into<String>,
        started_at: Instant,
        target: Option<TargetInfo>,
        checks: Vec<CheckResult>,
        evidence: Vec<EvidenceItem>,
        mut limitations: Vec<String>,
        strictness: Strictness,
    ) -> Self {
        let mut has_fail = false;
        let mut has_degraded = false;

        for check in &checks {
            match check.status {
                CheckStatus::Pass => {}
                CheckStatus::Fail => has_fail = true,
                CheckStatus::Degraded => {
                    has_degraded = true;
                    let note = match &check.reason {
                        Some(reason) => format!("{}: {reason}", check.name),
                        None => format!("{} was degraded", check.name),
                    };
                    if !limitations.contains(&note) {
                        limitations.push(note);
                    }
                }
            }
        }

        let (status, exit_code) = if has_fail {
            (CheckStatus::Fail, ExitCode::Fail)
        } else if has_degraded {
            match strictness {
                Strictness::Strict => (CheckStatus::Degraded, ExitCode::DegradedStrict),
                Strictness::Normal => (CheckStatus::Degraded, ExitCode::Pass),
            }
        } else {
            (CheckStatus::Pass, ExitCode::Pass)
        };

        let elapsed = started_at.elapsed().as_millis();
        let duration_ms = u64::try_from(elapsed).unwrap_or(u64::MAX);

        Self {
            schema_version: SCHEMA_VERSION.to_owned(),
            tool: tool.into(),
            status,
            exit_code: exit_code.as_u8(),
            duration_ms,
            target,
            checks,
            evidence,
            limitations,
        }
    }

    /// Override the exit code for environment/config conflicts (exit code 2).
    #[must_use]
    pub fn with_env_conflict(mut self) -> Self {
        self.status = CheckStatus::Fail;
        self.exit_code = ExitCode::EnvConflict.as_u8();
        self
    }

    pub fn to_json_pretty(&self) -> Result<String, CoreError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Convert all failed/degraded findings into a SARIF 2.1.0 JSON report for GitHub Code Scanning & IDEs.
    pub fn to_sarif_json(&self) -> Result<String, CoreError> {
        let mut results = Vec::new();
        for check in &self.checks {
            if check.status == CheckStatus::Pass {
                continue;
            }
            let level = match check.status {
                CheckStatus::Fail => "error",
                CheckStatus::Degraded => "warning",
                CheckStatus::Pass => "note",
            };
            if check.findings.is_empty() {
                results.push(serde_json::json!({
                    "ruleId": check.name,
                    "level": level,
                    "message": { "text": check.reason.clone().unwrap_or_else(|| check.name.clone()) }
                }));
            } else {
                for finding in &check.findings {
                    let mut item = serde_json::json!({
                        "ruleId": check.name,
                        "level": level,
                        "message": { "text": finding }
                    });
                    if let Some((uri, start_line)) = parse_finding_location(finding) {
                        item["locations"] = serde_json::json!([{
                            "physicalLocation": {
                                "artifactLocation": { "uri": uri },
                                "region": { "startLine": start_line }
                            }
                        }]);
                    }
                    results.push(item);
                }
            }
        }

        let sarif = serde_json::json!({
            "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
            "version": "2.1.0",
            "runs": [{
                "tool": {
                    "driver": {
                        "name": self.tool,
                        "version": env!("CARGO_PKG_VERSION")
                    }
                },
                "results": results
            }]
        });
        Ok(serde_json::to_string_pretty(&sarif)?)
    }
}

#[must_use]
fn parse_finding_location(finding: &str) -> Option<(String, usize)> {
    let first_token = finding.split_whitespace().next()?;
    let trimmed = first_token.trim_end_matches(':');
    let (file, line_str) = trimmed.rsplit_once(':')?;
    let line = line_str.parse::<usize>().ok()?;
    if file.is_empty() || line == 0 {
        return None;
    }
    Some((file.to_owned(), line))
}

#[must_use]
pub fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

pub fn hash_file(path: &Path) -> Result<String, CoreError> {
    let mut file = File::open(path).map_err(|source| CoreError::IoPath {
        path: path.to_path_buf(),
        source,
    })?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0_u8; 16 * 1024];
    loop {
        let read = file.read(&mut buf).map_err(|source| CoreError::IoPath {
            path: path.to_path_buf(),
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degraded_pass_respects_strictness() {
        let checks = vec![
            CheckResult::pass("fmt"),
            CheckResult::degraded("cargo_deny", "cargo-deny not installed"),
        ];

        let normal = EvidenceReceipt::finalize(
            "aa.lang.gate",
            Instant::now(),
            None,
            checks.clone(),
            Vec::new(),
            Vec::new(),
            Strictness::Normal,
        );
        assert_eq!(normal.status, CheckStatus::Degraded);
        assert_eq!(normal.exit_code, ExitCode::Pass.as_u8());
        assert_eq!(normal.limitations.len(), 1);

        let strict = EvidenceReceipt::finalize(
            "aa.lang.gate",
            Instant::now(),
            None,
            checks,
            Vec::new(),
            Vec::new(),
            Strictness::Strict,
        );
        assert_eq!(strict.status, CheckStatus::Degraded);
        assert_eq!(strict.exit_code, ExitCode::DegradedStrict.as_u8());
    }

    #[test]
    fn hash_bytes_is_deterministic() {
        assert_eq!(hash_bytes(b"hello"), hash_bytes(b"hello"));
        assert_ne!(hash_bytes(b"hello"), hash_bytes(b"world"));
    }

    #[test]
    fn emits_valid_sarif_2_1_0() {
        let receipt = EvidenceReceipt::finalize(
            "aa.web.audit",
            Instant::now(),
            None,
            vec![CheckResult::fail(
                "web_anti_slop_design",
                "1 finding",
                vec!["index.html:1 AI_SLOP_PURPLE_GLOW".to_owned()],
            )],
            Vec::new(),
            Vec::new(),
            Strictness::Normal,
        );
        let raw = receipt.to_sarif_json().unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(val["version"], "2.1.0");
        assert_eq!(val["runs"][0]["results"].as_array().unwrap().len(), 1);
        assert_eq!(
            val["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
            "index.html"
        );
        assert_eq!(
            val["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["region"]["startLine"],
            1
        );
    }
}
