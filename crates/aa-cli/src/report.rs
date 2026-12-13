use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{
    CheckResult, CheckStatus, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Html,
    Markdown,
}

/// Run a multi-engine health sweep (`lang audit`, `lang deps`, `sec scan`, `sec license`, optional `web audit`)
/// and render a self-contained HTML dashboard or Markdown report.
#[must_use]
pub fn run_report(
    cwd: &Path,
    format: ReportFormat,
    out_path: Option<&Path>,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let mut sub_receipts: Vec<EvidenceReceipt> = Vec::new();

    #[cfg(feature = "lang")]
    {
        sub_receipts.push(aa_lang::audit::run_audit(cwd, None, Strictness::Normal));
        sub_receipts.push(aa_lang::deps::run_deps(cwd, None, Strictness::Normal));
    }
    #[cfg(feature = "sec")]
    {
        sub_receipts.push(aa_sec::scan::run_scan(cwd, Strictness::Normal));
        sub_receipts.push(aa_sec::license::run_license(cwd, None, Strictness::Normal));
    }
    #[cfg(feature = "arch")]
    {
        sub_receipts.push(aa_arch::complexity::run_complexity(
            cwd,
            aa_arch::complexity::ComplexityThresholds::default(),
            Strictness::Normal,
        ));
        sub_receipts.push(aa_arch::boundaries::run_boundaries(
            cwd,
            None,
            Strictness::Normal,
        ));
    }
    #[cfg(feature = "web")]
    {
        if has_web_files(cwd) {
            sub_receipts.push(aa_web::audit::run_audit(cwd, Strictness::Normal));
        }
    }

    let (pass_cnt, fail_cnt, deg_cnt) = tally_checks(&sub_receipts);
    let grade = compute_grade(pass_cnt, fail_cnt, deg_cnt);

    let rendered = match format {
        ReportFormat::Html => render_html(cwd, grade, pass_cnt, fail_cnt, deg_cnt, &sub_receipts),
        ReportFormat::Markdown => {
            render_markdown(cwd, grade, pass_cnt, fail_cnt, deg_cnt, &sub_receipts)
        }
    };

    let default_name = match format {
        ReportFormat::Html => "report.html",
        ReportFormat::Markdown => "report.md",
    };
    let dest = out_path.map_or_else(|| cwd.join(".aa").join(default_name), Path::to_path_buf);
    let digest = hash_bytes(rendered.as_bytes());

    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    let write_res = dest
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&dest, &rendered));

    match write_res {
        Ok(()) => {
            if fail_cnt == 0 {
                checks.push(CheckResult::pass("report_generated"));
            } else {
                checks.push(CheckResult::fail(
                    "report_generated",
                    format!(
                        "grade={grade} ({pass_cnt} pass, {fail_cnt} fail, {deg_cnt} degraded) -> {}",
                        dest.display()
                    ),
                    collect_top_findings(&sub_receipts),
                ));
            }
            evidence.push(EvidenceItem {
                kind: match format {
                    ReportFormat::Html => "html_report".to_string(),
                    ReportFormat::Markdown => "markdown_report".to_string(),
                },
                artifact: dest.display().to_string(),
                blake3: Some(digest),
                summary: Some(format!(
                    "grade={grade}, engines={}, pass={pass_cnt}, fail={fail_cnt}, degraded={deg_cnt}",
                    sub_receipts.len()
                )),
            });
        }
        Err(err) => {
            checks.push(CheckResult::fail(
                "report_generated",
                format!("failed writing {}: {err}", dest.display()),
                Vec::new(),
            ));
        }
    }

    EvidenceReceipt::finalize(
        "aa.report",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}

fn has_web_files(cwd: &Path) -> bool {
    ["index.html", "package.json", "src/App.tsx", "app/page.tsx"]
        .iter()
        .any(|p| cwd.join(p).is_file())
}

fn tally_checks(receipts: &[EvidenceReceipt]) -> (usize, usize, usize) {
    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut deg = 0usize;
    for r in receipts {
        for c in &r.checks {
            match c.status {
                CheckStatus::Pass => pass += 1,
                CheckStatus::Fail => fail += 1,
                CheckStatus::Degraded => deg += 1,
            }
        }
    }
    (pass, fail, deg)
}

fn compute_grade(pass: usize, fail: usize, deg: usize) -> &'static str {
    if fail == 0 && deg == 0 && pass > 0 {
        "A+"
    } else if fail == 0 {
        "A"
    } else if fail == 1 {
        "B"
    } else if fail <= 3 {
        "C"
    } else if fail <= 6 {
        "D"
    } else {
        "F"
    }
}

fn collect_top_findings(receipts: &[EvidenceReceipt]) -> Vec<String> {
    let mut out = Vec::new();
    for r in receipts {
        for c in &r.checks {
            if c.status == CheckStatus::Fail {
                for f in c.findings.iter().take(5) {
                    out.push(format!("[{}] {f}", r.tool));
                }
            }
        }
    }
    out
}

fn render_markdown(
    cwd: &Path,
    grade: &str,
    pass: usize,
    fail: usize,
    deg: usize,
    receipts: &[EvidenceReceipt],
) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# `absolutely-anything` Health Report\n");
    let _ = writeln!(md, "- **Target:** `{}`", cwd.display());
    let _ = writeln!(md, "- **Overall Grade:** **{grade}**");
    let _ = writeln!(
        md,
        "- **Checks:** `{pass}` pass · `{fail}` fail · `{deg}` degraded\n"
    );
    let _ = writeln!(md, "| Engine | Status | Duration | Summary |");
    let _ = writeln!(md, "| :--- | :--- | ---: | :--- |");
    for r in receipts {
        let status = match r.exit_code {
            0 => "PASS",
            3 => "DEGRADED",
            _ => "FAIL",
        };
        let summary = r
            .evidence
            .first()
            .and_then(|e| e.summary.as_deref())
            .unwrap_or("—");
        let _ = writeln!(
            md,
            "| `{}` | **{}** | {}ms | {} |",
            r.tool, status, r.duration_ms, summary
        );
    }
    let findings = collect_top_findings(receipts);
    if !findings.is_empty() {
        let _ = writeln!(md, "\n## Findings\n");
        for f in findings {
            let _ = writeln!(md, "- `{f}`");
        }
    }
    md
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn render_html(
    cwd: &Path,
    grade: &str,
    pass: usize,
    fail: usize,
    deg: usize,
    receipts: &[EvidenceReceipt],
) -> String {
    let mut rows = String::new();
    for r in receipts {
        let (badge_cls, badge_txt) = match r.exit_code {
            0 => ("pass", "PASS"),
            3 => ("deg", "DEGRADED"),
            _ => ("fail", "FAIL"),
        };
        let summary = r
            .evidence
            .first()
            .and_then(|e| e.summary.as_deref())
            .unwrap_or("—");
        let _ = writeln!(
            rows,
            "<tr><td><code>{}</code></td><td><span class=\"pill {badge_cls}\">{badge_txt}</span></td><td class=\"num\">{}ms</td><td>{}</td></tr>",
            escape_html(&r.tool),
            r.duration_ms,
            escape_html(summary)
        );
    }

    let findings = collect_top_findings(receipts);
    let findings_html = if findings.is_empty() {
        "<p class=\"ok\">Zero failing findings across all executed engines.</p>".to_string()
    } else {
        let mut ul = String::from("<ul class=\"findings\">");
        for f in findings {
            let _ = writeln!(ul, "<li><code>{}</code></li>", escape_html(&f));
        }
        ul.push_str("</ul>");
        ul
    };

    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>absolutely-anything — Engineering Health Report</title>
<style>
  :root {{ --bg:#0d1117; --card:#161b22; --border:#30363d; --fg:#e6edf3; --muted:#8b949e; --pass:#2ea043; --fail:#f85149; --deg:#d29922; --accent:#ff5a26; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:32px; font-family:ui-sans-serif,system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--fg); line-height:1.5; }}
  .wrap {{ max-width:980px; margin:0 auto; }}
  header {{ display:flex; justify-content:space-between; align-items:center; border-bottom:1px solid var(--border); padding-bottom:20px; margin-bottom:24px; }}
  h1 {{ margin:0; font-size:1.5rem; letter-spacing:-0.02em; }}
  .sub {{ color:var(--muted); font-size:0.9rem; margin-top:4px; }}
  .grade {{ font-size:2.4rem; font-weight:800; color:var(--accent); border:2px solid var(--accent); border-radius:12px; padding:6px 20px; }}
  .kpis {{ display:grid; grid-template-columns:repeat(3,1fr); gap:16px; margin-bottom:24px; }}
  .card {{ background:var(--card); border:1px solid var(--border); border-radius:12px; padding:18px; }}
  .kpi-num {{ font-size:1.8rem; font-weight:700; }}
  .kpi-lbl {{ color:var(--muted); font-size:0.85rem; text-transform:uppercase; letter-spacing:0.06em; }}
  table {{ width:100%; border-collapse:collapse; background:var(--card); border:1px solid var(--border); border-radius:12px; overflow:hidden; margin-bottom:24px; }}
  th, td {{ padding:12px 16px; text-align:left; border-bottom:1px solid var(--border); }}
  th {{ color:var(--muted); font-size:0.8rem; text-transform:uppercase; letter-spacing:0.05em; }}
  .num {{ text-align:right; font-variant-numeric:tabular-nums; }}
  .pill {{ display:inline-block; padding:2px 10px; border-radius:999px; font-size:0.75rem; font-weight:700; }}
  .pass {{ background:rgba(46,160,67,0.18); color:#3fb950; }}
  .fail {{ background:rgba(248,81,73,0.18); color:#ff7b72; }}
  .deg {{ background:rgba(210,153,34,0.18); color:#e3b341; }}
  .ok {{ color:#3fb950; }}
  .findings {{ padding-left:20px; }}
  .findings li {{ margin:6px 0; }}
  code {{ font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:0.88em; }}
  footer {{ margin-top:32px; color:var(--muted); font-size:0.8rem; text-align:center; }}
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div>
      <h1>absolutely-anything — Engineering Health Report</h1>
      <div class="sub">Target: <code>{}</code></div>
    </div>
    <div class="grade">{grade}</div>
  </header>
  <section class="kpis">
    <div class="card"><div class="kpi-num" style="color:#3fb950">{pass}</div><div class="kpi-lbl">Checks Passed</div></div>
    <div class="card"><div class="kpi-num" style="color:#ff7b72">{fail}</div><div class="kpi-lbl">Checks Failed</div></div>
    <div class="card"><div class="kpi-num" style="color:#e3b341">{deg}</div><div class="kpi-lbl">Degraded</div></div>
  </section>
  <table>
    <thead><tr><th>Engine</th><th>Status</th><th class="num">Duration</th><th>Evidence Summary</th></tr></thead>
    <tbody>{rows}</tbody>
  </table>
  <section class="card">
    <h2 style="margin-top:0;font-size:1.1rem">Findings</h2>
    {findings_html}
  </section>
  <footer>Generated locally by <code>aa report</code> (v0.3.0) — zero telemetry, deterministic EvidenceReceipt.</footer>
</div>
</body>
</html>
"##,
        escape_html(&cwd.display().to_string())
    )
}
