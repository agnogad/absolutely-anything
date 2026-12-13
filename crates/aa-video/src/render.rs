use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, which_binary};
use serde_json::Value;

/// Serve a video composition locally via `axum` for interactive timeline scrubbing.
pub async fn preview_video(dir: &Path, port: u16) -> Result<(), String> {
    aa_game::serve_game(dir, port).await
}

/// Validate a programmatic video project (`composition.json`, `index.html`, `window.__AA_VIDEO__` contract).
#[must_use]
pub fn run_verify(dir: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    let comp_path = dir.join("composition.json");
    let index_path = dir.join("index.html");

    match fs::read_to_string(&comp_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    {
        Some(val) => {
            let fps = val.get("fps").and_then(Value::as_u64).unwrap_or(0);
            let total = val.get("total_frames").and_then(Value::as_u64).unwrap_or(0);
            if fps > 0 && total > 0 {
                checks.push(CheckResult::pass("video_composition_schema"));
                evidence.push(EvidenceItem {
                    kind: "video_meta".to_owned(),
                    artifact: comp_path.display().to_string(),
                    blake3: None,
                    summary: Some(format!("fps={fps}, total_frames={total}")),
                });
            } else {
                checks.push(CheckResult::fail(
                    "video_composition_schema",
                    "composition.json must declare positive fps and total_frames",
                    Vec::new(),
                ));
            }
        }
        None => {
            checks.push(CheckResult::fail(
                "video_composition_schema",
                "missing or invalid composition.json",
                Vec::new(),
            ));
        }
    }

    match fs::read_to_string(&index_path) {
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

/// Render preflight & pipeline entrypoint (checks composition + Chromium CDP + ffmpeg availability).
#[must_use]
pub fn run_render(dir: &Path, out_path: &Path, strictness: Strictness) -> EvidenceReceipt {
    let mut receipt = run_verify(dir, strictness);
    receipt.tool = "aa.video.render".to_owned();
    receipt.evidence.push(EvidenceItem {
        kind: "render_target".to_owned(),
        artifact: out_path.display().to_string(),
        blake3: None,
        summary: Some("Requires Chromium CDP + ffmpeg for deterministic MP4 encoding".to_owned()),
    });
    receipt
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
