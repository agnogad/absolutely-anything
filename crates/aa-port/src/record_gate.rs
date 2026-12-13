use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use serde_json::Value;

use crate::diff::{deep_diff_json, generate_perturbations, lock_known_diffs, parse_known_diffs};
use crate::harness::{invoke_unit_batch_stdio, invoke_unit_stdio};
pub use crate::selftest::run_port_selftest;
use crate::{RecordedCase, load_manifest, save_manifest, unit_dir};

fn read_jsonl_values(path: &Path) -> Result<Vec<Value>, String> {
    if path.is_dir() {
        let mut vals = Vec::new();
        let entries =
            fs::read_dir(path).map_err(|e| format!("read_dir {}: {e}", path.display()))?;
        let mut files: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for f in files {
            if matches!(
                f.extension().and_then(|e| e.to_str()),
                Some("jsonl" | "json")
            ) {
                vals.extend(read_jsonl_values(&f)?);
            }
        }
        return Ok(vals);
    }
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut vals = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val: Value = serde_json::from_str(trimmed)
            .map_err(|e| format!("{}:{}: invalid JSON: {e}", path.display(), idx + 1))?;
        vals.push(val);
    }
    Ok(vals)
}

fn read_recordings(path: &Path) -> Result<Vec<RecordedCase>, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut cases = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let case: RecordedCase = serde_json::from_str(trimmed)
            .map_err(|e| format!("{}:{}: invalid recording: {e}", path.display(), idx + 1))?;
        cases.push(case);
    }
    Ok(cases)
}

/// Record original unit outputs for each JSONL input into `.aa/port/<unit>/recordings.jsonl`.
#[must_use]
pub fn run_record(
    cwd: &Path,
    unit: &str,
    inputs_path: &Path,
    pin_clock: Option<&str>,
    source_cmd_override: Option<&str>,
    timeout_secs: u64,
) -> EvidenceReceipt {
    let started = Instant::now();
    let dir = unit_dir(cwd, unit);
    let mut manifest = match load_manifest(cwd, unit) {
        Ok(m) => m,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.port.record",
                started,
                Some(TargetInfo {
                    path: dir.display().to_string(),
                    target_lang: None,
                    content_blake3: None,
                }),
                vec![CheckResult::fail(
                    "load_manifest",
                    err.to_string(),
                    Vec::new(),
                )],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            )
            .with_env_conflict();
        }
    };

    if let Some(cmd) = source_cmd_override {
        manifest.source_cmd = cmd.to_owned();
    }
    if let Some(clock) = pin_clock {
        manifest.pin_clock = Some(clock.to_owned());
    }

    let inputs = match read_jsonl_values(inputs_path) {
        Ok(v) => v,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.port.record",
                started,
                None,
                vec![CheckResult::fail("read_inputs", err, Vec::new())],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            );
        }
    };

    let timeout = Duration::from_secs(timeout_secs);
    let mut recorded_lines = Vec::with_capacity(inputs.len());
    let mut errors = Vec::new();

    for (idx, input) in inputs.iter().enumerate() {
        let case_id = format!("case_{:04}", idx + 1);
        match invoke_unit_stdio(
            &manifest.source_cmd,
            cwd,
            input,
            manifest.pin_clock.as_deref(),
            timeout,
        ) {
            Ok(inv) => {
                let rec = RecordedCase {
                    case_id,
                    input: input.clone(),
                    output: inv.output,
                    exit_code: inv.exit_code,
                    stderr: inv.stderr,
                };
                match serde_json::to_string(&rec) {
                    Ok(line) => recorded_lines.push(line),
                    Err(err) => errors.push(err.to_string()),
                }
            }
            Err(err) => errors.push(format!("{case_id}: {err}")),
        }
    }

    let mut checks = Vec::new();
    let mut evidence = Vec::new();
    if errors.is_empty() {
        let payload = format!("{}\n", recorded_lines.join("\n"));
        let rec_path = dir.join("recordings.jsonl");
        if let Err(err) = fs::write(&rec_path, &payload) {
            checks.push(CheckResult::fail(
                "write_recordings",
                err.to_string(),
                Vec::new(),
            ));
        } else if let Err(err) = save_manifest(cwd, &manifest) {
            checks.push(CheckResult::fail(
                "save_manifest",
                err.to_string(),
                Vec::new(),
            ));
        } else {
            let mut check = CheckResult::pass("record_original");
            check.matched = Some(recorded_lines.len());
            check.total = Some(inputs.len());
            checks.push(check);
            evidence.push(EvidenceItem {
                kind: "recordings".to_owned(),
                artifact: rec_path.display().to_string(),
                blake3: Some(hash_bytes(payload.as_bytes())),
                summary: Some(format!("{} recorded cases", recorded_lines.len())),
            });
        }
    } else {
        checks.push(CheckResult::fail(
            "record_original",
            "one or more source invocations failed",
            errors,
        ));
    }

    EvidenceReceipt::finalize(
        "aa.port.record",
        started,
        Some(TargetInfo {
            path: dir.display().to_string(),
            target_lang: Some(manifest.target_lang),
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}

fn check_known_diffs(
    dir: &Path,
    expected_hash: &str,
    accept_hash: Option<&str>,
) -> Result<(BTreeSet<String>, Option<String>), String> {
    let kd_path = dir.join("known-diffs.jsonl");
    let raw = if kd_path.is_file() {
        fs::read_to_string(&kd_path).map_err(|e| format!("read {}: {e}", kd_path.display()))?
    } else {
        String::new()
    };
    let actual_hash = lock_known_diffs(&raw);
    if actual_hash != expected_hash {
        if accept_hash == Some(actual_hash.as_str()) {
            let parsed = parse_known_diffs(&raw)?;
            return Ok((parsed, Some(actual_hash)));
        }
        return Err(format!(
            "KNOWN_DIFFS_TAMPERED: expected blake3 {expected_hash}, got {actual_hash}; pass --accept-known-diffs {actual_hash} after review"
        ));
    }
    let parsed = parse_known_diffs(&raw)?;
    Ok((parsed, None))
}

/// Replay recorded cases against the target port and report exact JSON-path diffs.
#[must_use]
pub fn run_diff(cwd: &Path, unit: &str, timeout_secs: u64) -> EvidenceReceipt {
    let started = Instant::now();
    let dir = unit_dir(cwd, unit);
    let manifest = match load_manifest(cwd, unit) {
        Ok(m) => m,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.port.diff",
                started,
                None,
                vec![CheckResult::fail(
                    "load_manifest",
                    err.to_string(),
                    Vec::new(),
                )],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            )
            .with_env_conflict();
        }
    };

    let (allowed_diffs, _) = match check_known_diffs(&dir, &manifest.known_diffs_blake3, None) {
        Ok(v) => v,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.port.diff",
                started,
                Some(TargetInfo {
                    path: dir.display().to_string(),
                    target_lang: Some(manifest.target_lang.as_str().to_owned()),
                    content_blake3: None,
                }),
                vec![CheckResult::fail("known_diffs_lock", err, Vec::new())],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            );
        }
    };

    let cases = match read_recordings(&dir.join("recordings.jsonl")) {
        Ok(c) => c,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.port.diff",
                started,
                None,
                vec![CheckResult::fail("read_recordings", err, Vec::new())],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            );
        }
    };

    let timeout = Duration::from_secs(timeout_secs);
    let mut findings = Vec::new();
    let mut matched = 0_usize;

    for case in &cases {
        match invoke_unit_stdio(
            &manifest.target_cmd,
            cwd,
            &case.input,
            manifest.pin_clock.as_deref(),
            timeout,
        ) {
            Ok(inv) => {
                let mut diffs = Vec::new();
                if inv.exit_code != case.exit_code {
                    diffs.push(format!(
                        "exit_code: expected {}, actual {}",
                        case.exit_code, inv.exit_code
                    ));
                }
                deep_diff_json(&case.output, &inv.output, "$", &mut diffs);
                if diffs.is_empty() || allowed_diffs.contains(&case.case_id) {
                    matched += 1;
                } else {
                    for d in diffs {
                        findings.push(format!("{}: {d}", case.case_id));
                    }
                }
            }
            Err(err) => findings.push(format!("{}: target invocation failed: {err}", case.case_id)),
        }
    }

    let mut check = if findings.is_empty() {
        CheckResult::pass("recorded_replay")
    } else {
        CheckResult::fail(
            "recorded_replay",
            format!(
                "{} mismatch(es) across {} cases",
                findings.len(),
                cases.len()
            ),
            findings,
        )
    };
    check.matched = Some(matched);
    check.total = Some(cases.len());

    EvidenceReceipt::finalize(
        "aa.port.diff",
        started,
        Some(TargetInfo {
            path: dir.display().to_string(),
            target_lang: Some(manifest.target_lang),
            content_blake3: None,
        }),
        vec![check],
        Vec::new(),
        Vec::new(),
        Strictness::Normal,
    )
}

/// Full differential gate: known-diffs lock + recorded replay + perturbed fuzzing.
#[must_use]
pub fn run_gate(
    cwd: &Path,
    unit: &str,
    fuzz_count: usize,
    accept_known_diffs: Option<&str>,
    strictness: Strictness,
    timeout_secs: u64,
) -> EvidenceReceipt {
    let started = Instant::now();
    let dir = unit_dir(cwd, unit);
    let mut manifest = match load_manifest(cwd, unit) {
        Ok(m) => m,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.port.gate",
                started,
                None,
                vec![CheckResult::fail(
                    "load_manifest",
                    err.to_string(),
                    Vec::new(),
                )],
                Vec::new(),
                Vec::new(),
                strictness,
            )
            .with_env_conflict();
        }
    };

    let mut checks = Vec::new();
    let allowed_diffs =
        match check_known_diffs(&dir, &manifest.known_diffs_blake3, accept_known_diffs) {
            Ok((set, updated_hash)) => {
                if let Some(new_hash) = updated_hash {
                    manifest.known_diffs_blake3 = new_hash;
                    if let Err(err) = save_manifest(cwd, &manifest) {
                        checks.push(CheckResult::fail(
                            "save_known_diffs_lock",
                            err.to_string(),
                            Vec::new(),
                        ));
                    }
                }
                checks.push(CheckResult::pass("known_diffs_lock"));
                set
            }
            Err(err) => {
                checks.push(CheckResult::fail("known_diffs_lock", err, Vec::new()));
                return EvidenceReceipt::finalize(
                    "aa.port.gate",
                    started,
                    Some(TargetInfo {
                        path: dir.display().to_string(),
                        target_lang: Some(manifest.target_lang.as_str().to_owned()),
                        content_blake3: None,
                    }),
                    checks,
                    Vec::new(),
                    Vec::new(),
                    strictness,
                );
            }
        };

    let cases = match read_recordings(&dir.join("recordings.jsonl")) {
        Ok(c) => c,
        Err(err) => {
            checks.push(CheckResult::fail("read_recordings", err, Vec::new()));
            return EvidenceReceipt::finalize(
                "aa.port.gate",
                started,
                None,
                checks,
                Vec::new(),
                Vec::new(),
                strictness,
            );
        }
    };

    let timeout = Duration::from_secs(timeout_secs);

    // 1. Replay recorded cases.
    let mut replay_findings = Vec::new();
    let mut replay_matched = 0_usize;
    for case in &cases {
        match invoke_unit_stdio(
            &manifest.target_cmd,
            cwd,
            &case.input,
            manifest.pin_clock.as_deref(),
            timeout,
        ) {
            Ok(inv) => {
                let mut diffs = Vec::new();
                if inv.exit_code != case.exit_code {
                    diffs.push(format!("exit_code {} != {}", inv.exit_code, case.exit_code));
                }
                deep_diff_json(&case.output, &inv.output, "$", &mut diffs);
                if diffs.is_empty() || allowed_diffs.contains(&case.case_id) {
                    replay_matched += 1;
                } else {
                    for d in diffs {
                        replay_findings.push(format!("{}: {d}", case.case_id));
                    }
                }
            }
            Err(err) => replay_findings.push(format!("{}: {err}", case.case_id)),
        }
    }
    let mut replay_check = if replay_findings.is_empty() {
        CheckResult::pass("recorded_replay")
    } else {
        CheckResult::fail(
            "recorded_replay",
            format!("{} mismatch(es)", replay_findings.len()),
            replay_findings,
        )
    };
    replay_check.matched = Some(replay_matched);
    replay_check.total = Some(cases.len());
    checks.push(replay_check);

    // 2. Fresh perturbed boundary inputs against BOTH original and port.
    let seeds: Vec<Value> = cases.iter().map(|c| c.input.clone()).collect();
    let perturbed = generate_perturbations(&seeds, fuzz_count);
    let mut fuzz_findings = Vec::new();
    let mut fuzz_matched = 0_usize;

    for (idx, input) in perturbed.iter().enumerate() {
        let orig = invoke_unit_stdio(
            &manifest.source_cmd,
            cwd,
            input,
            manifest.pin_clock.as_deref(),
            timeout,
        );
        let port = invoke_unit_stdio(
            &manifest.target_cmd,
            cwd,
            input,
            manifest.pin_clock.as_deref(),
            timeout,
        );
        match (orig, port) {
            (Ok(o), Ok(p)) => {
                let mut diffs = Vec::new();
                if o.exit_code != p.exit_code {
                    diffs.push(format!("exit_code {} != {}", p.exit_code, o.exit_code));
                }
                deep_diff_json(&o.output, &p.output, "$", &mut diffs);
                if diffs.is_empty() {
                    fuzz_matched += 1;
                } else {
                    for d in diffs {
                        fuzz_findings.push(format!("fuzz_{idx} input={input}: {d}"));
                    }
                }
            }
            (Err(e), _) => fuzz_findings.push(format!("fuzz_{idx} source error: {e}")),
            (_, Err(e)) => fuzz_findings.push(format!("fuzz_{idx} target error: {e}")),
        }
    }

    let mut fuzz_check = if fuzz_findings.is_empty() {
        CheckResult::pass("perturbed_fuzz")
    } else {
        CheckResult::fail(
            "perturbed_fuzz",
            format!("{} divergence(s) on perturbed inputs", fuzz_findings.len()),
            fuzz_findings,
        )
    };
    fuzz_check.matched = Some(fuzz_matched);
    fuzz_check.total = Some(perturbed.len());
    checks.push(fuzz_check);

    // 3. Target language static hygiene check when a scaffolded Rust/Go crate/module exists.
    let audit_target = match manifest.target_lang.as_str() {
        "rust" => Some((dir.join("rust"), aa_lang::Lang::Rust)),
        "go" => Some((dir.join("go"), aa_lang::Lang::Go)),
        _ => None,
    };
    if let Some((target_dir, audit_lang)) = audit_target
        && target_dir.is_dir()
    {
        let audit_res = aa_lang::audit::run_audit(&target_dir, Some(audit_lang), strictness);
        if audit_res.exit_code == 0 {
            checks.push(CheckResult::pass("target_lang_hygiene"));
        } else {
            let findings = audit_res
                .checks
                .into_iter()
                .flat_map(|c| c.findings)
                .collect();
            checks.push(CheckResult::fail(
                "target_lang_hygiene",
                "target port failed static language hygiene audit",
                findings,
            ));
        }
    }

    EvidenceReceipt::finalize(
        "aa.port.gate",
        started,
        Some(TargetInfo {
            path: dir.display().to_string(),
            target_lang: Some(manifest.target_lang),
            content_blake3: None,
        }),
        checks,
        Vec::new(),
        vec![format!(
            "Untested input distributions outside {} recorded + {} perturbed cases may still diverge.",
            cases.len(),
            perturbed.len()
        )],
        strictness,
    )
}

/// Warmed-up latency benchmark comparing original vs port on recorded inputs.
#[must_use]
pub fn run_bench(cwd: &Path, unit: &str, iters: usize, timeout_secs: u64) -> EvidenceReceipt {
    let started = Instant::now();
    let dir = unit_dir(cwd, unit);
    let manifest = match load_manifest(cwd, unit) {
        Ok(m) => m,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.port.bench",
                started,
                None,
                vec![CheckResult::fail(
                    "load_manifest",
                    err.to_string(),
                    Vec::new(),
                )],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            )
            .with_env_conflict();
        }
    };

    let cases = match read_recordings(&dir.join("recordings.jsonl")) {
        Ok(c) if !c.is_empty() => c,
        Ok(_) => {
            return EvidenceReceipt::finalize(
                "aa.port.bench",
                started,
                None,
                vec![CheckResult::fail(
                    "read_recordings",
                    "no recorded cases to benchmark",
                    Vec::new(),
                )],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            );
        }
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.port.bench",
                started,
                None,
                vec![CheckResult::fail("read_recordings", err, Vec::new())],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            );
        }
    };

    let timeout = Duration::from_secs(timeout_secs);
    let runs = iters.max(1);
    let batch_mult = 25_usize;
    let mut batch = Vec::with_capacity(cases.len() * batch_mult);
    for _ in 0..batch_mult {
        for c in &cases {
            batch.push(c.input.clone());
        }
    }
    let calls_per_run = u128::try_from(batch.len()).unwrap_or(1);

    let mut orig_total_us = 0_u128;
    let mut port_total_us = 0_u128;
    let mut completed_runs = 0_u128;

    for _ in 0..runs {
        if let (Ok((_, o_us)), Ok((_, p_us))) = (
            invoke_unit_batch_stdio(
                &manifest.source_cmd,
                cwd,
                &batch,
                manifest.pin_clock.as_deref(),
                timeout,
            ),
            invoke_unit_batch_stdio(
                &manifest.target_cmd,
                cwd,
                &batch,
                manifest.pin_clock.as_deref(),
                timeout,
            ),
        ) {
            orig_total_us = orig_total_us.saturating_add(o_us);
            port_total_us = port_total_us.saturating_add(p_us);
            completed_runs += 1;
        }
    }

    let denom = completed_runs.max(1).saturating_mul(calls_per_run);
    let source_us_per_call = orig_total_us / denom;
    let target_us_per_call = port_total_us / denom;
    #[expect(
        clippy::cast_precision_loss,
        reason = "benchmark microsecond totals are small enough for f64 ratio display"
    )]
    let speedup = if port_total_us > 0 {
        (orig_total_us as f64) / (port_total_us as f64)
    } else {
        1.0
    };

    let mut limitations = Vec::new();
    if speedup < 1.0 {
        limitations.push(format!(
            "Target port is slower ({speedup:.2}x) than source under stdio batching — do not ship purely for speed without in-process FFI."
        ));
    }

    let summary = format!(
        "iters={runs}, batch_calls={calls_per_run}, source_us_per_call={source_us_per_call}, target_us_per_call={target_us_per_call}, speedup={speedup:.2}x"
    );

    EvidenceReceipt::finalize(
        "aa.port.bench",
        started,
        Some(TargetInfo {
            path: dir.display().to_string(),
            target_lang: Some(manifest.target_lang),
            content_blake3: None,
        }),
        vec![CheckResult::pass("port_bench")],
        vec![EvidenceItem {
            kind: "bench_summary".to_owned(),
            artifact: unit.to_owned(),
            blake3: None,
            summary: Some(summary),
        }],
        limitations,
        Strictness::Normal,
    )
}
