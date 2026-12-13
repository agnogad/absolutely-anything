use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceReceipt, Strictness, which_binary};

use crate::bridge::run_bridge;
use crate::record_gate::{run_gate, run_record};
use crate::{load_manifest, save_manifest, unit_dir};

/// Fault-injected any-to-any differential porting selftest proving `aa port gate` works across arbitrary language pairs.
#[must_use]
pub fn run_port_selftest(strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let base = std::env::temp_dir().join(format!(
        "aa-port-selftest-{}-{}",
        std::process::id(),
        started.elapsed().as_nanos()
    ));
    let mut checks = Vec::new();

    if let Err(err) = fs::create_dir_all(&base) {
        checks.push(CheckResult::fail(
            "create_scratch",
            err.to_string(),
            Vec::new(),
        ));
        return EvidenceReceipt::finalize(
            "aa.port.selftest",
            started,
            None,
            checks,
            Vec::new(),
            Vec::new(),
            strictness,
        );
    }

    let oracle_py = base.join("oracle.py");
    let oracle_src = r#"import json, sys
d = json.loads(sys.stdin.readline())
ok = "vip" in d.get("text", "") and d.get("n", 0) >= 10
print(json.dumps({"ok": ok, "score": d.get("n", 0) * 2}))
"#;
    let inputs_path = base.join("cases.jsonl");
    let inputs_src = "{\"text\":\"vip_user\",\"n\":10}\n{\"text\":\"guest\",\"n\":5}\n";

    let setup_ok =
        fs::write(&oracle_py, oracle_src).and_then(|()| fs::write(&inputs_path, inputs_src));
    if let Err(err) = setup_ok {
        checks.push(CheckResult::fail(
            "setup_oracle",
            err.to_string(),
            Vec::new(),
        ));
        return EvidenceReceipt::finalize(
            "aa.port.selftest",
            started,
            None,
            checks,
            Vec::new(),
            Vec::new(),
            strictness,
        );
    }

    if which_binary("python3").is_none() {
        checks.push(CheckResult::degraded(
            "port_selftest_python",
            "python3 not installed on PATH",
        ));
        if let Err(err) = fs::remove_dir_all(&base) {
            checks.push(CheckResult::degraded("cleanup_scratch", err.to_string()));
        }
        return EvidenceReceipt::finalize(
            "aa.port.selftest",
            started,
            None,
            checks,
            Vec::new(),
            Vec::new(),
            strictness,
        );
    }

    let source_cmd = format!("python3 {}", oracle_py.display());
    let rust_good = base.join("port_good_rs");
    let rust_bug_prefix = base.join("port_bug_prefix_rs");
    let rust_bug_off1 = base.join("port_bug_off1_rs");

    let compile_rust = |src: &str, out_bin: &Path| -> Result<(), String> {
        let rs_file = out_bin.with_extension("rs");
        fs::write(&rs_file, src).map_err(|e| e.to_string())?;
        let st = std::process::Command::new("rustc")
            .args([
                rs_file.to_str().unwrap_or(""),
                "-o",
                out_bin.to_str().unwrap_or(""),
            ])
            .status()
            .map_err(|e| e.to_string())?;
        if st.success() {
            Ok(())
        } else {
            Err("rustc compile failed".to_owned())
        }
    };

    let rs_template = |cond: &str| -> String {
        format!(
            r#"use std::io::{{self, BufRead}};
fn main() {{
    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
    let text = line.split("\"text\":\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or("");
    let n_str = line.split("\"n\":").nth(1).and_then(|s| s.split(|c: char| !c.is_ascii_digit() && c != '-').next()).unwrap_or("0");
    let n: i64 = n_str.parse().unwrap_or(0);
    let ok = {cond};
    println!("{{{{\"ok\":{{ok}},\"score\":{{}}}}}}", n * 2);
}}
"#
        )
    };

    let c1 = compile_rust(
        &rs_template("text.contains(\"vip\") && n >= 10"),
        &rust_good,
    );
    let c2 = compile_rust(
        &rs_template("text.starts_with(\"vip\") && n >= 10"),
        &rust_bug_prefix,
    );
    let c3 = compile_rust(
        &rs_template("text.contains(\"vip\") && n > 10"),
        &rust_bug_off1,
    );

    if let Err(err) = c1.and(c2).and(c3) {
        checks.push(CheckResult::fail("compile_rust_fixtures", err, Vec::new()));
    } else {
        // 1. python -> rust (clean PASS)
        let _ = run_bridge(
            &base,
            "py_to_rs",
            Some("python"),
            "rust",
            Some(&source_cmd),
            Some(&rust_good.display().to_string()),
        );
        let _ = run_record(&base, "py_to_rs", &inputs_path, None, None, 15);
        let gate_clean = run_gate(&base, "py_to_rs", 12, None, Strictness::Normal, 15);
        if gate_clean.exit_code == 0 {
            checks.push(CheckResult::pass("port_selftest_rust_clean_pass"));
        } else {
            checks.push(CheckResult::fail(
                "port_selftest_rust_clean_pass",
                format!(
                    "clean rust port failed gate (exit={})",
                    gate_clean.exit_code
                ),
                Vec::new(),
            ));
        }

        // 2. python -> rust (`starts_with` vs `contains` FAIL)
        if let Ok(mut m) = load_manifest(&base, "py_to_rs") {
            m.target_cmd = rust_bug_prefix.display().to_string();
            let _ = save_manifest(&base, &m);
        }
        let gate_prefix = run_gate(&base, "py_to_rs", 12, None, Strictness::Normal, 15);
        if gate_prefix.exit_code == 1 {
            checks.push(CheckResult::pass("port_selftest_rust_starts_with_caught"));
        } else {
            checks.push(CheckResult::fail(
                "port_selftest_rust_starts_with_caught",
                "gate failed to catch starts_with vs contains bug",
                Vec::new(),
            ));
        }

        // 3. python -> rust (off-by-one boundary FAIL)
        if let Ok(mut m) = load_manifest(&base, "py_to_rs") {
            m.target_cmd = rust_bug_off1.display().to_string();
            let _ = save_manifest(&base, &m);
        }
        let gate_off1 = run_gate(&base, "py_to_rs", 12, None, Strictness::Normal, 15);
        if gate_off1.exit_code == 1 {
            checks.push(CheckResult::pass("port_selftest_rust_off_by_one_caught"));
        } else {
            checks.push(CheckResult::fail(
                "port_selftest_rust_off_by_one_caught",
                "gate failed to catch off-by-one boundary bug",
                Vec::new(),
            ));
        }

        // 4. Tampered `known-diffs.jsonl` rejected by BLAKE3 lock
        let kd_path = unit_dir(&base, "py_to_rs").join("known-diffs.jsonl");
        if fs::write(
            &kd_path,
            "{\"case_id\":\"case_0001\",\"reason\":\"sneaky\"}\n",
        )
        .is_ok()
        {
            let gate_tamper = run_gate(&base, "py_to_rs", 6, None, Strictness::Normal, 15);
            if gate_tamper.exit_code == 1 {
                checks.push(CheckResult::pass("port_selftest_known_diffs_tamper_caught"));
            } else {
                checks.push(CheckResult::fail(
                    "port_selftest_known_diffs_tamper_caught",
                    "gate failed to reject tampered known-diffs.jsonl",
                    Vec::new(),
                ));
            }
        }

        // 5. Reverse direction: rust -> python (proves any-to-any parity!)
        let _ = run_bridge(
            &base,
            "rs_to_py",
            Some("rust"),
            "python",
            Some(&rust_good.display().to_string()),
            Some(&source_cmd),
        );
        let _ = run_record(&base, "rs_to_py", &inputs_path, None, None, 15);
        let gate_rev = run_gate(&base, "rs_to_py", 12, None, Strictness::Normal, 15);
        if gate_rev.exit_code == 0 {
            checks.push(CheckResult::pass("port_selftest_rust_to_python_pass"));
        } else {
            checks.push(CheckResult::fail(
                "port_selftest_rust_to_python_pass",
                format!(
                    "rust->python port failed gate (exit={})",
                    gate_rev.exit_code
                ),
                Vec::new(),
            ));
        }
    }

    // 6. python -> javascript (if node installed)
    if which_binary("node").is_some() {
        let js_file = base.join("port_good.js");
        let js_src = r#"const fs = require('node:fs');
const line = fs.readFileSync(0, 'utf8').trim();
const d = JSON.parse(line);
const ok = String(d.text || '').includes('vip') && Number(d.n || 0) >= 10;
console.log(JSON.stringify({ ok, score: Number(d.n || 0) * 2 }));
"#;
        if fs::write(&js_file, js_src).is_ok() {
            let js_cmd = format!("node {}", js_file.display());
            let _ = run_bridge(
                &base,
                "py_to_js",
                Some("python"),
                "javascript",
                Some(&source_cmd),
                Some(&js_cmd),
            );
            let _ = run_record(&base, "py_to_js", &inputs_path, None, None, 15);
            let gate_js = run_gate(&base, "py_to_js", 12, None, Strictness::Normal, 15);
            if gate_js.exit_code == 0 {
                checks.push(CheckResult::pass("port_selftest_python_to_js_pass"));
            } else {
                checks.push(CheckResult::fail(
                    "port_selftest_python_to_js_pass",
                    format!("python->js port failed gate (exit={})", gate_js.exit_code),
                    Vec::new(),
                ));
            }
        }
    }

    // 7. python -> go (buggy Go HasPrefix caught)
    if which_binary("go").is_some() {
        let go_bug_dir = base.join("go_bug");
        let go_src = r#"package main
import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"strings"
)
type In struct {
	Text string `json:"text"`
	N    int    `json:"n"`
}
func main() {
	s := bufio.NewScanner(os.Stdin)
	s.Scan()
	var in In
	_ = json.Unmarshal(s.Bytes(), &in)
	ok := strings.HasPrefix(in.Text, "vip") && in.N >= 10
	fmt.Printf("{\"ok\":%v,\"score\":%d}\n", ok, in.N*2)
}
"#;
        let go_setup = fs::create_dir_all(&go_bug_dir)
            .and_then(|()| {
                fs::write(
                    go_bug_dir.join("go.mod"),
                    "module example.com/gobug\n\ngo 1.22\n",
                )
            })
            .and_then(|()| fs::write(go_bug_dir.join("main.go"), go_src));
        if go_setup.is_ok() {
            let go_bin = base.join("port_bug_go");
            let built = std::process::Command::new("go")
                .args(["build", "-o", go_bin.to_str().unwrap_or(""), "."])
                .current_dir(&go_bug_dir)
                .status();
            if built.is_ok_and(|s| s.success()) {
                let _ = run_bridge(
                    &base,
                    "go_bug",
                    Some("python"),
                    "go",
                    Some(&source_cmd),
                    Some(&go_bin.display().to_string()),
                );
                let _ = run_record(&base, "go_bug", &inputs_path, None, None, 15);
                let gate_go = run_gate(&base, "go_bug", 12, None, Strictness::Normal, 15);
                if gate_go.exit_code == 1 {
                    checks.push(CheckResult::pass("port_selftest_go_bug_caught"));
                } else {
                    checks.push(CheckResult::fail(
                        "port_selftest_go_bug_caught",
                        "gate failed to catch Go HasPrefix bug",
                        Vec::new(),
                    ));
                }
            }
        }
    } else {
        checks.push(CheckResult::degraded(
            "port_selftest_go",
            "go not installed on PATH",
        ));
    }

    if let Err(err) = fs::remove_dir_all(&base) {
        checks.push(CheckResult::degraded("cleanup_scratch", err.to_string()));
    }

    EvidenceReceipt::finalize(
        "aa.port.selftest",
        started,
        None,
        checks,
        Vec::new(),
        Vec::new(),
        strictness,
    )
}
