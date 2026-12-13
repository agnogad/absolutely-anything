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
    assert_eq!(tools_resp["result"]["tools"].as_array().unwrap().len(), 17);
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
    assert_eq!(langs_val["evidence"].as_array().unwrap().len(), 22);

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

    // 3. Custom language (`cobol` -> `umay`) with custom `--target-cmd`.
    let bridge_custom = Command::new(aa_bin())
        .args([
            "port",
            "bridge",
            "ledger",
            "--from",
            "cobol",
            "--to",
            "umay",
            "--target-cmd",
            "umay run main.um",
            "--json",
            "--cwd",
        ])
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(bridge_custom.status.code(), Some(0));
    assert!(dir.join(".aa/port/ledger/umay/CONTRACT.md").is_file());

    let _ = fs::remove_dir_all(&dir);
}
