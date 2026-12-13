use std::path::Path;
use std::time::{Duration, Instant};

use aa_core::{
    CheckResult, EvidenceItem, EvidenceReceipt, SandboxConfig, Strictness, TargetInfo, hash_bytes,
    run_sandboxed,
};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifyVerdict {
    Win,
    Inconclusive,
    Regression,
    OutputMismatch,
}

fn median_f64(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n.is_multiple_of(2) {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    } else {
        sorted[n / 2]
    }
}

fn iqr_noise_pct(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n < 3 {
        return 0.0;
    }
    let q1 = sorted[n / 4];
    let q3 = sorted[(3 * n) / 4];
    let med = median_f64(sorted).max(0.001);
    ((q3 - q1) / med) * 100.0
}

fn timed_run(cmd: &str, cfg: &SandboxConfig) -> Result<(f64, String), String> {
    let t0 = Instant::now();
    let out = run_sandboxed("sh", &["-c", cmd], cfg).map_err(|e| e.to_string())?;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if out.exit_code != 0 {
        return Err(format!("exited {}: {}", out.exit_code, out.stderr));
    }
    Ok((elapsed_ms, hash_bytes(out.stdout.as_bytes())))
}

/// Noise-controlled interleaved A/B benchmark with exact BLAKE3 output parity verification (fast-anything discipline).
#[must_use]
pub fn run_verify(
    cwd: &Path,
    baseline_cmd: &str,
    candidate_cmd: &str,
    runs: usize,
    strictness: Strictness,
    timeout_secs: u64,
) -> EvidenceReceipt {
    let started = Instant::now();
    let count = runs.clamp(3, 31);
    let mut cfg = SandboxConfig::new(cwd.to_path_buf());
    cfg.timeout = Duration::from_secs(timeout_secs);

    let mut base_times = Vec::with_capacity(count);
    let mut cand_times = Vec::with_capacity(count);
    let mut base_hash: Option<String> = None;
    let mut cand_hash: Option<String> = None;

    // Interleave A-B-A-B... to cancel out thermal throttling & OS scheduling drift.
    for i in 0..count {
        let (a_first, b_second) = if i.is_multiple_of(2) {
            (baseline_cmd, candidate_cmd)
        } else {
            (candidate_cmd, baseline_cmd)
        };

        let res_a = timed_run(a_first, &cfg);
        let res_b = timed_run(b_second, &cfg);

        let (base_res, cand_res) = if i.is_multiple_of(2) {
            (res_a, res_b)
        } else {
            (res_b, res_a)
        };

        match (base_res, cand_res) {
            (Ok((bt, bh)), Ok((ct, ch))) => {
                base_times.push(bt);
                cand_times.push(ct);
                base_hash = Some(bh);
                cand_hash = Some(ch);
            }
            (Err(e), _) => {
                return EvidenceReceipt::finalize(
                    "aa.fast.verify",
                    started,
                    None,
                    vec![CheckResult::fail("baseline_exec", e, Vec::new())],
                    Vec::new(),
                    Vec::new(),
                    strictness,
                );
            }
            (_, Err(e)) => {
                return EvidenceReceipt::finalize(
                    "aa.fast.verify",
                    started,
                    None,
                    vec![CheckResult::fail("candidate_exec", e, Vec::new())],
                    Vec::new(),
                    Vec::new(),
                    strictness,
                );
            }
        }
    }

    let mut checks = Vec::new();
    let parity_ok = base_hash == cand_hash;
    if parity_ok {
        checks.push(CheckResult::pass("output_parity_blake3"));
    } else {
        checks.push(CheckResult::fail(
            "output_parity_blake3",
            "candidate stdout BLAKE3 hash does not match baseline",
            vec![format!(
                "baseline={:?}, candidate={:?}",
                base_hash, cand_hash
            )],
        ));
    }

    base_times.sort_by(f64::total_cmp);
    cand_times.sort_by(f64::total_cmp);

    let base_med = median_f64(&base_times);
    let cand_med = median_f64(&cand_times);
    let noise_pct = iqr_noise_pct(&base_times);
    let gain_pct = if base_med > 0.0 {
        ((base_med - cand_med) / base_med) * 100.0
    } else {
        0.0
    };
    let speedup = if cand_med > 0.0 {
        base_med / cand_med
    } else {
        1.0
    };

    let verdict = if !parity_ok {
        VerifyVerdict::OutputMismatch
    } else if gain_pct < -3.0 {
        VerifyVerdict::Regression
    } else if gain_pct >= 3.0 && gain_pct > noise_pct * 1.25 {
        VerifyVerdict::Win
    } else {
        VerifyVerdict::Inconclusive
    };

    match verdict {
        VerifyVerdict::Win => checks.push(CheckResult::pass("fast_speedup_verdict")),
        VerifyVerdict::Inconclusive => checks.push(CheckResult::degraded(
            "fast_speedup_verdict",
            format!(
                "INCONCLUSIVE: gain {gain_pct:.1}% is within timing noise ({noise_pct:.1}% IQR); refusing to claim a win"
            ),
        )),
        VerifyVerdict::Regression => checks.push(CheckResult::fail(
            "fast_speedup_verdict",
            format!("REGRESSION: candidate is slower ({gain_pct:.1}%)"),
            Vec::new(),
        )),
        VerifyVerdict::OutputMismatch => checks.push(CheckResult::fail(
            "fast_speedup_verdict",
            "OUTPUT_MISMATCH: candidate output differs from baseline",
            Vec::new(),
        )),
    }

    let summary = format!(
        "verdict={verdict:?}, runs={count}, baseline_median_ms={base_med:.2}, candidate_median_ms={cand_med:.2}, speedup={speedup:.2}x, gain={gain_pct:.1}%, noise_iqr={noise_pct:.1}%"
    );

    EvidenceReceipt::finalize(
        "aa.fast.verify",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: None,
            content_blake3: base_hash,
        }),
        checks,
        vec![EvidenceItem {
            kind: "ab_benchmark".to_owned(),
            artifact: format!("{baseline_cmd} vs {candidate_cmd}"),
            blake3: cand_hash,
            summary: Some(summary),
        }],
        Vec::new(),
        strictness,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_accepts_clear_win_and_rejects_output_mismatch() {
        let dir = std::env::temp_dir();
        let win = run_verify(
            &dir,
            "sleep 0.04 && printf ok",
            "printf ok",
            5,
            Strictness::Normal,
            15,
        );
        assert_eq!(win.exit_code, 0);

        let mismatch = run_verify(&dir, "printf a", "printf b", 3, Strictness::Normal, 15);
        assert_eq!(mismatch.exit_code, 1);
    }
}
