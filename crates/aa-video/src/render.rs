use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aa_core::{
    CheckResult, EvidenceItem, EvidenceReceipt, SandboxConfig, Strictness, TargetInfo, hash_file,
    run_sandboxed, which_binary,
};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

/// Serve a video composition locally via `axum` for interactive timeline scrubbing.
pub async fn preview_video(dir: &Path, port: u16) -> Result<(), String> {
    aa_game::serve_game(dir, port).await
}

fn read_composition_meta(dir: &Path) -> Result<(u32, u32, u32, u32), String> {
    let comp_path = dir.join("composition.json");
    let raw =
        fs::read_to_string(&comp_path).map_err(|e| format!("read {}: {e}", comp_path.display()))?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse composition.json: {e}"))?;
    let fps = u32::try_from(val.get("fps").and_then(Value::as_u64).unwrap_or(0)).unwrap_or(0);
    let total =
        u32::try_from(val.get("total_frames").and_then(Value::as_u64).unwrap_or(0)).unwrap_or(0);
    let width =
        u32::try_from(val.get("width").and_then(Value::as_u64).unwrap_or(1280)).unwrap_or(1280);
    let height =
        u32::try_from(val.get("height").and_then(Value::as_u64).unwrap_or(720)).unwrap_or(720);
    if fps == 0 || total == 0 {
        return Err("composition.json must declare positive fps and total_frames".to_owned());
    }
    Ok((fps, total, width, height))
}

/// Validate a programmatic video project (`composition.json`, `index.html`, `window.__AA_VIDEO__` contract).
#[must_use]
pub fn run_verify(dir: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    match read_composition_meta(dir) {
        Ok((fps, total, width, height)) => {
            checks.push(CheckResult::pass("video_composition_schema"));
            evidence.push(EvidenceItem {
                kind: "video_meta".to_owned(),
                artifact: dir.join("composition.json").display().to_string(),
                blake3: None,
                summary: Some(format!("{width}x{height}@{fps}fps, total_frames={total}")),
            });
        }
        Err(err) => {
            checks.push(CheckResult::fail(
                "video_composition_schema",
                err,
                Vec::new(),
            ));
        }
    }

    match fs::read_to_string(dir.join("index.html")) {
        Ok(html) if html.contains("window.__AA_VIDEO__") => {
            checks.push(CheckResult::pass("video_seek_contract"));
        }
        Ok(_) => {
            checks.push(CheckResult::fail(
                "video_seek_contract",
                "index.html missing deterministic window.__AA_VIDEO__ seek hook",
                Vec::new(),
            ));
        }
        Err(err) => {
            checks.push(CheckResult::fail(
                "video_seek_contract",
                err.to_string(),
                Vec::new(),
            ));
        }
    }

    if aa_game::discover_chrome().is_none() {
        checks.push(CheckResult::degraded(
            "video_renderer_chromium",
            "Chromium/Chrome not found; install chromium or set AA_CHROME_BIN for frame rendering",
        ));
    } else {
        checks.push(CheckResult::pass("video_renderer_chromium"));
    }

    if which_binary("ffmpeg").is_none() {
        checks.push(CheckResult::degraded(
            "video_encoder_ffmpeg",
            "ffmpeg not installed on PATH; required for MP4/WebM encoding",
        ));
    } else {
        checks.push(CheckResult::pass("video_encoder_ffmpeg"));
    }

    EvidenceReceipt::finalize(
        "aa.video.verify",
        started,
        Some(TargetInfo {
            path: dir.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}

/// Deterministically render a programmatic video frame-by-frame via headless Chromium CDP and optional `ffmpeg`.
pub async fn run_render(
    dir: &Path,
    out_path: &Path,
    strictness: Strictness,
    timeout_secs: u64,
) -> EvidenceReceipt {
    let started = Instant::now();
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    let (fps, total_frames, width, height) = match read_composition_meta(dir) {
        Ok(meta) => {
            checks.push(CheckResult::pass("video_composition_schema"));
            meta
        }
        Err(err) => {
            checks.push(CheckResult::fail(
                "video_composition_schema",
                err,
                Vec::new(),
            ));
            return EvidenceReceipt::finalize(
                "aa.video.render",
                started,
                Some(TargetInfo {
                    path: dir.display().to_string(),
                    target_lang: None,
                    content_blake3: None,
                }),
                checks,
                evidence,
                Vec::new(),
                strictness,
            );
        }
    };

    let Some(chrome_bin) = aa_game::discover_chrome() else {
        checks.push(CheckResult::degraded(
            "video_renderer_chromium",
            "Chromium/Chrome not found; install chromium or set AA_CHROME_BIN",
        ));
        return EvidenceReceipt::finalize(
            "aa.video.render",
            started,
            Some(TargetInfo {
                path: dir.display().to_string(),
                target_lang: None,
                content_blake3: None,
            }),
            checks,
            evidence,
            Vec::new(),
            strictness,
        );
    };

    let frames_dir = out_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(".aa-video-frames");
    if let Err(err) = fs::create_dir_all(&frames_dir) {
        checks.push(CheckResult::fail(
            "create_frames_dir",
            err.to_string(),
            Vec::new(),
        ));
        return EvidenceReceipt::finalize(
            "aa.video.render",
            started,
            None,
            checks,
            evidence,
            Vec::new(),
            strictness,
        );
    }

    let (addr, server_handle) = match aa_game::spawn_ephemeral_server(dir).await {
        Ok(pair) => pair,
        Err(err) => {
            checks.push(CheckResult::fail("ephemeral_server", err, Vec::new()));
            return EvidenceReceipt::finalize(
                "aa.video.render",
                started,
                None,
                checks,
                evidence,
                Vec::new(),
                strictness,
            );
        }
    };

    let url = format!("http://{addr}/");
    let capture_res = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        capture_frames_cdp(&chrome_bin, &url, total_frames, width, height, &frames_dir),
    )
    .await;
    server_handle.abort();

    match capture_res {
        Ok(Ok(captured)) => {
            let mut c = CheckResult::pass("video_capture_frames");
            c.matched = Some(captured);
            c.total = Some(total_frames as usize);
            checks.push(c);
        }
        Ok(Err(err)) => {
            checks.push(CheckResult::fail("video_capture_frames", err, Vec::new()));
            return EvidenceReceipt::finalize(
                "aa.video.render",
                started,
                None,
                checks,
                evidence,
                Vec::new(),
                strictness,
            );
        }
        Err(_) => {
            checks.push(CheckResult::fail(
                "video_capture_frames",
                format!("frame capture timed out after {timeout_secs}s"),
                Vec::new(),
            ));
            return EvidenceReceipt::finalize(
                "aa.video.render",
                started,
                None,
                checks,
                evidence,
                Vec::new(),
                strictness,
            );
        }
    }

    if which_binary("ffmpeg").is_some() {
        let mut cfg = SandboxConfig::new(dir.to_path_buf());
        cfg.timeout = Duration::from_secs(timeout_secs);
        let pattern = frames_dir.join("frame_%05d.png").display().to_string();
        let fps_str = fps.to_string();
        let out_str = out_path.display().to_string();
        match run_sandboxed(
            "ffmpeg",
            &[
                "-y",
                "-framerate",
                &fps_str,
                "-i",
                &pattern,
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                &out_str,
            ],
            &cfg,
        ) {
            Ok(out) if out.exit_code == 0 => {
                checks.push(CheckResult::pass("video_encode_ffmpeg"));
                evidence.push(EvidenceItem {
                    kind: "rendered_video".to_owned(),
                    artifact: out_str,
                    blake3: hash_file(out_path).ok(),
                    summary: Some(format!("{width}x{height}@{fps}fps, {total_frames} frames")),
                });
            }
            Ok(out) => {
                checks.push(CheckResult::fail(
                    "video_encode_ffmpeg",
                    format!("ffmpeg exited {}", out.exit_code),
                    vec![out.stderr],
                ));
            }
            Err(err) => {
                checks.push(CheckResult::fail(
                    "video_encode_ffmpeg",
                    err.to_string(),
                    Vec::new(),
                ));
            }
        }
    } else {
        checks.push(CheckResult::degraded(
            "video_encode_ffmpeg",
            "ffmpeg not installed on PATH; PNG frames saved without MP4 encoding",
        ));
        evidence.push(EvidenceItem {
            kind: "rendered_frames".to_owned(),
            artifact: frames_dir.display().to_string(),
            blake3: None,
            summary: Some(format!("{total_frames} PNG frames")),
        });
    }

    EvidenceReceipt::finalize(
        "aa.video.render",
        started,
        Some(TargetInfo {
            path: dir.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}

async fn capture_frames_cdp(
    chrome_bin: &Path,
    url: &str,
    total_frames: u32,
    width: u32,
    height: u32,
    frames_dir: &Path,
) -> Result<usize, String> {
    let win_size = format!("--window-size={width},{height}");
    let mut child = Command::new(chrome_bin)
        .args([
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            &win_size,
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
        .ok_or_else(|| "chrome stderr unavailable".to_owned())?;
    let ws_url = tokio::task::spawn_blocking(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if let Some(pos) = line.find("ws://") {
                return Some(line[pos..].trim().to_owned());
            }
        }
        None
    })
    .await
    .map_err(|e| format!("join stderr: {e}"))?
    .ok_or_else(|| "Chrome did not emit DevTools ws:// URL".to_owned())?;

    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .map_err(|e| format!("connect CDP: {e}"))?;
    let mut next_id = 1_u64;

    let _ = cdp_call(&mut ws, &mut next_id, "Page.enable", json!({})).await?;
    let _ = cdp_call(
        &mut ws,
        &mut next_id,
        "Page.navigate",
        json!({ "url": url }),
    )
    .await?;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let mut written = 0_usize;
    for frame in 0..total_frames {
        let expr = format!("window.__AA_VIDEO__.seek({frame})");
        let _ = cdp_call(
            &mut ws,
            &mut next_id,
            "Runtime.evaluate",
            json!({ "expression": expr }),
        )
        .await?;
        let shot = cdp_call(
            &mut ws,
            &mut next_id,
            "Page.captureScreenshot",
            json!({ "format": "png" }),
        )
        .await?;
        if let Some(b64) = shot.pointer("/result/data").and_then(Value::as_str)
            && let Ok(png) = base64::engine::general_purpose::STANDARD.decode(b64)
        {
            let file = frames_dir.join(format!("frame_{frame:05}.png"));
            fs::write(&file, png).map_err(|e| format!("write {}: {e}", file.display()))?;
            written += 1;
        }
    }

    let _ = child.kill();
    let _ = child.wait();
    Ok(written)
}

async fn cdp_call<S>(
    ws: &mut S,
    next_id: &mut u64,
    method: &str,
    params: Value,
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
        if let Message::Text(text) = msg
            && let Ok(val) = serde_json::from_str::<Value>(&text)
            && val.get("id").and_then(Value::as_u64) == Some(id)
        {
            return Ok(val);
        }
    }
    Err(format!("CDP closed waiting for {method}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scaffold::{VideoConfig, VideoTemplate, run_new};

    #[test]
    fn scaffolds_and_verifies_video_contract() {
        let dir = std::env::temp_dir().join(format!("aa-video-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let cfg = VideoConfig {
            title: "Launch Promo".to_owned(),
            template: VideoTemplate::Promo,
            width: 1280,
            height: 720,
            fps: 30,
            duration_secs: 4,
        };
        let created = run_new(&dir, "promo", &cfg);
        assert_eq!(created.exit_code, 0);

        let verified = run_verify(&dir.join("promo"), Strictness::Normal);
        assert_eq!(verified.exit_code, 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
