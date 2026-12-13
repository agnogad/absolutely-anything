use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, which_binary};

use crate::scan::scan_hotspots;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanMode {
    Auto,
    Native,
    Port,
}

/// Recommend native in-language optimizations vs high-payoff `aa port` targets based on static hotspots and host compilers.
#[must_use]
pub fn run_plan(cwd: &Path, mode: PlanMode, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let detected = aa_lang::detect_lang(cwd);
    let hotspots = scan_hotspots(cwd);
    let mut evidence = Vec::new();

    if matches!(mode, PlanMode::Auto | PlanMode::Native) {
        evidence.push(EvidenceItem {
            kind: "native_plan".to_owned(),
            artifact: detected.map_or("unknown", |l| l.as_str()).to_owned(),
            blake3: None,
            summary: Some(format!(
                "{} in-language hotspot(s) found; fix loop allocations/lookups first and prove with `aa fast verify`",
                hotspots.len()
            )),
        });
    }

    if matches!(mode, PlanMode::Auto | PlanMode::Port) {
        let mut native_targets = Vec::new();
        for (lang, bin) in [
            ("rust", "cargo"),
            ("go", "go"),
            ("zig", "zig"),
            ("cpp", "c++"),
        ] {
            if which_binary(bin).is_some() {
                native_targets.push(lang);
            }
        }
        evidence.push(EvidenceItem {
            kind: "port_plan".to_owned(),
            artifact: native_targets.join(","),
            blake3: None,
            summary: Some(format!(
                "Available native port targets on host: [{}]. Use `aa port bridge <unit> --to <lang>` for hot-path extraction.",
                native_targets.join(", ")
            )),
        });
    }

    EvidenceReceipt::finalize(
        "aa.fast.plan",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: detected.map(|l| l.as_str().to_owned()),
            content_blake3: None,
        }),
        vec![CheckResult::pass("fast_plan")],
        evidence,
        Vec::new(),
        strictness,
    )
}
