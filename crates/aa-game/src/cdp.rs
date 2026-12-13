use std::env;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aa_core::{
    CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes, which_binary,
};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::serve::spawn_ephemeral_server;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailMode {
    Summary,
    Detailed,
}

/// Discover a local Chromium/Chrome executable across `AA_CHROME_BIN` and standard PATH names.
#[must_use]
pub fn discover_chrome() -> Option<PathBuf> {
    if let Ok(override_bin) = env::var("AA_CHROME_BIN") {
        let p = PathBuf::from(override_bin.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    for candidate in [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "brave",
    ] {
        if let Some(found) = which_binary(candidate) {
            return Some(found);
        }
    }
    None
}

/// Verify a browser game: static contract + pure-Rust CDP runtime/console/invariant/PNG probes.
pub async fn run_verify(
    dir: &Path,
    _details: DetailMode,
    screenshots_dir: Option<&Path>,
    strictness: Strictness,
    timeout_secs: u64,
) -> EvidenceReceipt {
    let started = Instant::now();
    let mut checks = Vec::new();
    let mut evidence = Vec::new();
    let mut limitations = Vec::new();

    // 1. Static contract check (`index.html`, `rules.json`, `window.__AA_ENV__`).
    let index_path = dir.join("index.html");
    let rules_path = dir.join("rules.json");
    let index_src = match fs::read_to_string(&index_path) {
        Ok(s) => s,
        Err(err) => {
            checks.push(CheckResult::fail(
                "game_static_index",
                err.to_string(),
                Vec::new(),
            ));
            return EvidenceReceipt::finalize(
                "aa.game.verify",
                started,
                Some(TargetInfo {
                    path: dir.display().to_string(),
                    target_lang: None,
                    content_blake3: None,
                }),
                checks,
                evidence,
                limitations,
                strictness,
            );
        }
    };

    if index_src.contains("window.__AA_ENV__") {
        checks.push(CheckResult::pass("game_env_contract"));
    } else {
        checks.push(CheckResult::fail(
            "game_env_contract",
            "index.html missing window.__AA_ENV__ agent hook",
            Vec::new(),
        ));
    }

    if let Ok(rules_raw) = fs::read_to_string(&rules_path)
        && serde_json::from_str::<Value>(&rules_raw).is_ok()
    {
        checks.push(CheckResult::pass("game_rules_json"));
    } else {
        checks.push(CheckResult::fail(
            "game_rules_json",
            "missing or invalid rules.json",
            Vec::new(),
        ));
    }

    // 2. Headless Chromium CDP verification.
    let Some(chrome_bin) = discover_chrome() else {
        checks.push(CheckResult::degraded(
            "cdp_browser_verify",
            "Chromium/Chrome binary not found; set AA_CHROME_BIN or install chromium",
        ));
        return EvidenceReceipt::finalize(
            "aa.game.verify",
            started,
            Some(TargetInfo {
                path: dir.display().to_string(),
                target_lang: None,
                content_blake3: None,
            }),
            checks,
            evidence,
            limitations,
            strictness,
        );
    };

    let (addr, server_handle) = match spawn_ephemeral_server(dir).await {
        Ok(pair) => pair,
        Err(err) => {
            checks.push(CheckResult::fail("ephemeral_server", err, Vec::new()));
            return EvidenceReceipt::finalize(
                "aa.game.verify",
                started,
                None,
                checks,
                evidence,
                limitations,
                strictness,
            );
        }
    };

    let url = format!("http://{addr}/");
    let cdp_result = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        run_cdp_probe(&chrome_bin, &url, screenshots_dir, &mut evidence),
    )
    .await;

    server_handle.abort();

    match cdp_result {
        Ok(Ok(cdp_checks)) => checks.extend(cdp_checks),
        Ok(Err(err)) => {
            checks.push(CheckResult::fail("cdp_browser_verify", err, Vec::new()));
        }
        Err(_) => {
            checks.push(CheckResult::fail(
                "cdp_browser_verify",
                format!("CDP verification timed out after {timeout_secs}s"),
                Vec::new(),
            ));
        }
    }

    limitations.push("CDP probe validates boot, zero runtime errors, and window.__AA_ENV__ win/reset invariants.".to_owned());

    EvidenceReceipt::finalize(
        "aa.game.verify",
        started,
        Some(TargetInfo {
            path: dir.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        limitations,
        strictness,
    )
}

async fn run_cdp_probe(
    chrome_bin: &Path,
    url: &str,
    screenshots_dir: Option<&Path>,
    evidence: &mut Vec<EvidenceItem>,
) -> Result<Vec<CheckResult>, String> {
    let mut child = Command::new(chrome_bin)
        .args([
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            "--remote-debugging-port=0",
            "about:blank",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn chrome: {e}"))?;

    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "chrome stderr not captured".to_owned())?;

    let ws_url = tokio::task::spawn_blocking(move || {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(pos) = line.find("ws://") {
                return Some(line[pos..].trim().to_owned());
            }
        }
        None
    })
    .await
    .map_err(|e| format!("join stderr reader: {e}"))?
    .ok_or_else(|| "Chrome did not emit DevTools ws:// endpoint".to_owned())?;

    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .map_err(|e| format!("connect CDP ws: {e}"))?;

    let mut next_id = 1_u64;
    let mut console_errors: Vec<String> = Vec::new();

    // Helper closure-style macro via async fn: send command and collect events until matching id.
    let _ = send_cdp(
        &mut ws,
        &mut next_id,
        "Runtime.enable",
        json!({}),
        &mut console_errors,
    )
    .await?;
    let _ = send_cdp(
        &mut ws,
        &mut next_id,
        "Page.enable",
        json!({}),
        &mut console_errors,
    )
    .await?;
    let _ = send_cdp(
        &mut ws,
        &mut next_id,
        "Page.navigate",
        json!({ "url": url }),
        &mut console_errors,
    )
    .await?;

    tokio::time::sleep(Duration::from_millis(500)).await;

    // Step through window.__AA_ENV__ actions and verify win + reset invariants.
    let eval_expr = r#"(() => {
        if (!window.__AA_ENV__) return { ok: false, reason: "missing __AA_ENV__" };
        const start = window.__AA_ENV__.reset();
        let cur = start;
        for (let i = 0; i < 10 && !cur.done; i++) { cur = window.__AA_ENV__.step("advance"); }
        const won = Boolean(cur.won);
        const afterReset = window.__AA_ENV__.reset();
        return { ok: won && afterReset.score === 0 && !afterReset.done, won, finalState: cur, afterReset };
    })()"#;

    let eval_res = send_cdp(
        &mut ws,
        &mut next_id,
        "Runtime.evaluate",
        json!({ "expression": eval_expr, "returnByValue": true }),
        &mut console_errors,
    )
    .await?;

    if let Some(out_dir) = screenshots_dir {
        let shot = send_cdp(
            &mut ws,
            &mut next_id,
            "Page.captureScreenshot",
            json!({ "format": "png" }),
            &mut console_errors,
        )
        .await?;
        if let Some(b64) = shot.pointer("/result/data").and_then(Value::as_str)
            && let Ok(png) = base64::engine::general_purpose::STANDARD.decode(b64)
            && fs::create_dir_all(out_dir).is_ok()
        {
            let png_path = out_dir.join("verify_frame.png");
            if fs::write(&png_path, &png).is_ok() {
                evidence.push(EvidenceItem {
                    kind: "screenshot".to_owned(),
                    artifact: png_path.display().to_string(),
                    blake3: Some(hash_bytes(&png)),
                    summary: Some(format!("{} bytes PNG", png.len())),
                });
            }
        }
    }

    let _ = child.kill();
    let _ = child.wait();

    let mut checks = Vec::new();
    if console_errors.is_empty() {
        checks.push(CheckResult::pass("cdp_zero_runtime_errors"));
    } else {
        checks.push(CheckResult::fail(
            "cdp_zero_runtime_errors",
            format!("{} console/runtime error(s)", console_errors.len()),
            console_errors,
        ));
    }

    let invariant_ok = eval_res
        .pointer("/result/result/value/ok")
        .and_then(Value::as_bool)
        == Some(true);
    if invariant_ok {
        checks.push(CheckResult::pass("cdp_env_invariants"));
    } else {
        checks.push(CheckResult::fail(
            "cdp_env_invariants",
            "window.__AA_ENV__ win/reset invariant check failed",
            vec![eval_res.to_string()],
        ));
    }

    Ok(checks)
}

async fn send_cdp<S>(
    ws: &mut S,
    next_id: &mut u64,
    method: &str,
    params: Value,
    console_errors: &mut Vec<String>,
) -> Result<Value, String>
where
    S: SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error>
        + StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    let id = *next_id;
    *next_id += 1;
    let payload = json!({ "id": id, "method": method, "params": params }).to_string();
    ws.send(Message::Text(payload.into()))
        .await
        .map_err(|e| format!("CDP send {method}: {e}"))?;

    while let Some(msg) = ws.next().await {
        let msg = msg.map_err(|e| format!("CDP recv {method}: {e}"))?;
        let Message::Text(text) = msg else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if val.get("method").and_then(Value::as_str) == Some("Runtime.exceptionThrown") {
            console_errors.push(format!("exceptionThrown: {val}"));
        } else if val.get("method").and_then(Value::as_str) == Some("Runtime.consoleAPICalled")
            && val.pointer("/params/type").and_then(Value::as_str) == Some("error")
        {
            console_errors.push(format!("console.error: {val}"));
        }
        if val.get("id").and_then(Value::as_u64) == Some(id) {
            return Ok(val);
        }
    }
    Err(format!("CDP WebSocket closed waiting for {method}"))
}
