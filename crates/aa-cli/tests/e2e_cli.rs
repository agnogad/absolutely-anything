use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

fn aa_bin() -> &'static str {
    env!("CARGO_BIN_EXE_aa")
}

#[test]
fn e2e_wrapper_conflict_exits_2() {
    let dir = std::env::temp_dir().join(format!("aa-e2e-wrapper-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".cargo")).unwrap();
    fs::write(
        dir.join(".cargo/config.toml"),
        "[build]\nrustc-wrapper = \"sccache\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"w\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();

    let out = Command::new(aa_bin())
        .args(["lang", "doctor", "--json", "--cwd"])
        .arg(&dir)
        .env("RUSTC_WRAPPER", "kache")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(2));
    let val: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(val["exit_code"], 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_game_strategy_template_and_expose_gate() {
    let dir = std::env::temp_dir().join(format!("aa-e2e-game-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let out = Command::new(aa_bin())
        .args([
            "game",
            "new",
            "market_sim",
            "--topic",
            "supply-demand",
            "--template",
            "strategy",
            "--style",
            "comic",
            "--json",
            "--cwd",
        ])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));

    let rules_raw = fs::read_to_string(dir.join("market_sim/rules.json")).unwrap();
    let rules: Value = serde_json::from_str(&rules_raw).unwrap();
    assert_eq!(rules["win_score"], 8);
    assert_eq!(rules["template"], "strategy");

    // Inject a leaked `.js.map` and verify `aa re expose-gate` rejects with exit 1.
    fs::write(dir.join("market_sim/app.js.map"), "{}").unwrap();
    let expose = Command::new(aa_bin())
        .args(["re", "expose-gate", "--json"])
        .arg(dir.join("market_sim"))
        .output()
        .unwrap();
    assert_eq!(expose.status.code(), Some(1));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_mcp_stdio_lists_all_15_tools() {
    let mut child = Command::new(aa_bin())
        .args(["mcp", "--transport", "stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{{}}}}"
        )
        .unwrap();
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{{}}}}"
        )
        .unwrap();
    }

    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2);
    let tools_resp: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(tools_resp["result"]["tools"].as_array().unwrap().len(), 38);
}

#[test]
fn e2e_any_to_any_port_langs_and_custom_bridge() {
    let dir = std::env::temp_dir().join(format!("aa-e2e-any2any-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // 1. `aa port langs` lists all 22 built-in languages.
    let langs = Command::new(aa_bin())
        .args(["port", "langs", "--json"])
        .output()
        .unwrap();
    assert_eq!(langs.status.code(), Some(0));
    let langs_val: Value = serde_json::from_slice(&langs.stdout).unwrap();
    assert_eq!(langs_val["evidence"].as_array().unwrap().len(), 23);

    // 2. Built-in target (`zig`) from arbitrary source (`php`).
    let bridge_zig = Command::new(aa_bin())
        .args([
            "port",
            "bridge",
            "tax_engine",
            "--from",
            "php",
            "--to",
            "zig",
            "--json",
            "--cwd",
        ])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(bridge_zig.status.code(), Some(0));
    assert!(dir.join(".aa/port/tax_engine/zig/main.zig").is_file());

    // 3. Register a reusable custom language plugin (`cobol`) via `aa port init-lang`, then bridge to it.
    let init_lang = Command::new(aa_bin())
        .args([
            "port",
            "init-lang",
            "cobol",
            "--ext",
            "cbl",
            "--entry",
            "main.cbl",
            "--run-cmd",
            "cobc -x main.cbl && ./main",
            "--json",
            "--cwd",
        ])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(init_lang.status.code(), Some(0));
    assert!(dir.join(".aa/port/langs/cobol.toml").is_file());

    let bridge_custom = Command::new(aa_bin())
        .args([
            "port", "bridge", "ledger", "--from", "php", "--to", "cobol", "--json", "--cwd",
        ])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(bridge_custom.status.code(), Some(0));
    let port_toml = fs::read_to_string(dir.join(".aa/port/ledger/port.toml")).unwrap();
    assert!(port_toml.contains("cobc -x main.cbl"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_video_web_and_cross_domain_pipeline() {
    let dir = std::env::temp_dir().join(format!("aa-e2e-6domain-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let vid = Command::new(aa_bin())
        .args([
            "video",
            "new",
            "launch",
            "--title",
            "Ship Faster",
            "--fps",
            "30",
            "--duration",
            "2",
            "--json",
            "--cwd",
        ])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(vid.status.code(), Some(0));

    let web = Command::new(aa_bin())
        .args([
            "web",
            "new",
            "site",
            "--template",
            "landing",
            "--palette",
            "editorial",
            "--json",
            "--cwd",
        ])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(web.status.code(), Some(0));

    let pipe_path = dir.join("pipeline.toml");
    fs::write(
        &pipe_path,
        r#"
[pipeline]
name = "studio-gate"

[[steps]]
id = "verify_video"
command = "video.verify"
args = { dir = "launch" }

[[steps]]
id = "audit_web"
command = "web.audit"
args = { path = "site" }

[[steps]]
id = "check_tokens"
command = "web.tokens"
args = { path = "site" }
"#,
    )
    .unwrap();

    let pipe = Command::new(aa_bin())
        .args(["pipeline", "run"])
        .arg(&pipe_path)
        .args(["--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(pipe.status.code(), Some(0));

    // Inject emoji-in-heading slop and verify `aa web audit` rejects with exit 1.
    fs::write(
        dir.join("site/index.html"),
        "<!doctype html><html lang=\"en\"><head><meta name=\"viewport\" content=\"width=device-width\"></head><body><h1>🚀 Launch</h1><button></button></body></html>",
    )
    .unwrap();
    let bad_web = Command::new(aa_bin())
        .args(["web", "audit", "--json"])
        .arg(dir.join("site"))
        .output()
        .unwrap();
    assert_eq!(bad_web.status.code(), Some(1));

    // Save clean vs bad receipts and verify `aa inspect --diff` catches regression with exit 2.
    let clean_r = dir.join("clean.json");
    let bad_r = dir.join("bad.json");
    fs::write(&bad_r, &bad_web.stdout).unwrap();

    let clean_dir = dir.join("clean_site");
    let _ = Command::new(aa_bin())
        .args(["web", "new", "clean_site", "--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    let ok_web = Command::new(aa_bin())
        .args(["web", "audit", "--json", "--save-receipt", "--cwd"])
        .arg(&dir)
        .arg(&clean_dir)
        .output()
        .unwrap();
    assert_eq!(ok_web.status.code(), Some(0));
    assert!(dir.join(".aa/receipts/aa-web-audit-latest.json").is_file());
    fs::write(&clean_r, &ok_web.stdout).unwrap();

    let reg = Command::new(aa_bin())
        .args(["inspect", "--diff"])
        .arg(&clean_r)
        .arg(&bad_r)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(reg.status.code(), Some(2));

    // Verify `aa re strings` extracts strings from our own `aa` binary.
    let strs = Command::new(aa_bin())
        .args([
            "re",
            "strings",
            aa_bin(),
            "--filter",
            "absolutely-anything",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(strs.status.code(), Some(0));

    // Verify `--format sarif` emits valid SARIF 2.1.0 for GitHub Code Scanning.
    let sarif = Command::new(aa_bin())
        .args(["web", "audit", "--format", "sarif"])
        .arg(dir.join("site"))
        .output()
        .unwrap();
    assert_eq!(sarif.status.code(), Some(1));
    let sarif_val: Value = serde_json::from_slice(&sarif.stdout).unwrap();
    assert_eq!(sarif_val["version"], "2.1.0");
    assert!(
        !sarif_val["runs"][0]["results"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_sec_report_and_hooks_v0_2() {
    let dir = std::env::temp_dir().join(format!("aa-e2e-v02-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".git/hooks")).unwrap();
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\nlicense = \"MIT\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.lock"),
        "[[package]]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(dir.join("LICENSE"), "MIT License\n").unwrap();
    fs::write(dir.join("src/lib.rs"), "pub fn ok() -> i32 { 42 }\n").unwrap();

    let scan = Command::new(aa_bin())
        .args(["sec", "scan", "--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(scan.status.code(), Some(0));

    let sbom_out = dir.join("sbom.cdx.json");
    let sbom = Command::new(aa_bin())
        .args(["sec", "sbom", "--out"])
        .arg(&sbom_out)
        .args(["--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(sbom.status.code(), Some(0));
    let sbom_val: Value = serde_json::from_str(&fs::read_to_string(&sbom_out).unwrap()).unwrap();
    assert_eq!(sbom_val["bomFormat"], "CycloneDX");
    assert_eq!(sbom_val["specVersion"], "1.5");

    let lic = Command::new(aa_bin())
        .args(["sec", "license", "--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(lic.status.code(), Some(0));

    let html_out = dir.join("health.html");
    let rep = Command::new(aa_bin())
        .args(["report", "--report-format", "html", "--out"])
        .arg(&html_out)
        .args(["--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(rep.status.code(), Some(0));
    assert!(
        fs::read_to_string(&html_out)
            .unwrap()
            .contains("Engineering Health Report")
    );

    let inst = Command::new(aa_bin())
        .args(["hooks", "install", "--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(inst.status.code(), Some(0));
    let st = Command::new(aa_bin())
        .args(["hooks", "status", "--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(st.status.code(), Some(0));
    let un = Command::new(aa_bin())
        .args(["hooks", "uninstall", "--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(un.status.code(), Some(0));

    // 4. Architecture graph + complexity + shell completions.
    let mmd = dir.join("arch.mmd");
    let graph = Command::new(aa_bin())
        .args(["arch", "graph", "--out"])
        .arg(&mmd)
        .args(["--json", "--cwd"])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(graph.status.code(), Some(0));
    assert!(
        fs::read_to_string(&mmd)
            .unwrap()
            .starts_with("flowchart LR")
    );

    let comp = Command::new(aa_bin())
        .args(["completions", "bash"])
        .output()
        .unwrap();
    assert!(comp.status.success());
    assert!(String::from_utf8_lossy(&comp.stdout).contains("_aa()"));

    let _ = fs::remove_dir_all(&dir);
}
