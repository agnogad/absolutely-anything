use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoTemplate {
    Promo,
    Explainer,
    Demo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoConfig {
    pub title: String,
    pub template: VideoTemplate,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_secs: u32,
}

/// Scaffold a deterministic programmatic video composition (Remotion/Hyperframes style) with `composition.json` and `window.__AA_VIDEO__`.
#[must_use]
pub fn run_new(cwd: &Path, name: &str, cfg: &VideoConfig) -> EvidenceReceipt {
    let started = Instant::now();
    let root = cwd.join(name);
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    if root.exists() {
        checks.push(CheckResult::fail(
            "scaffold_video",
            format!("target directory already exists: {}", root.display()),
            Vec::new(),
        ));
        return EvidenceReceipt::finalize(
            "aa.video.new",
            started,
            Some(TargetInfo {
                path: root.display().to_string(),
                target_lang: None,
                content_blake3: None,
            }),
            checks,
            evidence,
            Vec::new(),
            Strictness::Normal,
        );
    }

    let total_frames = cfg.fps.saturating_mul(cfg.duration_secs).max(1);
    let composition_json = serde_json::to_string_pretty(&serde_json::json!({
        "name": name,
        "title": cfg.title,
        "template": cfg.template,
        "width": cfg.width,
        "height": cfg.height,
        "fps": cfg.fps,
        "duration_secs": cfg.duration_secs,
        "total_frames": total_frames,
        "scenes": [
            { "id": "intro", "from": 0, "to": total_frames / 3, "label": "Hook" },
            { "id": "core", "from": total_frames / 3, "to": (total_frames * 2) / 3, "label": "Core Proof" },
            { "id": "outro", "from": (total_frames * 2) / 3, "to": total_frames, "label": "Call to Action" }
        ]
    }))
    .unwrap_or_else(|_| "{}".to_owned());

    let index_html = format!(
        r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title} — aa video</title>
  <style>
    * {{ box-sizing: border-box; margin: 0; padding: 0; }}
    body {{ background: #0c0d10; color: #f8fafc; font-family: system-ui, sans-serif; display: grid; place-items: center; min-height: 100vh; }}
    #stage {{ width: {w}px; height: {h}px; max-width: 96vw; max-height: 82vh; aspect-ratio: {w} / {h}; background: #111318; border: 1px solid #262934; position: relative; overflow: hidden; display: flex; flex-direction: column; justify-content: center; padding: 6%; }}
    .eyebrow {{ font-size: 14px; letter-spacing: 0.14em; text-transform: uppercase; color: #f97316; margin-bottom: 16px; }}
    .headline {{ font-size: clamp(28px, 5vw, 72px); font-weight: 800; line-height: 1.05; transform: translateY(calc((1 - var(--enter, 1)) * 28px)); opacity: var(--enter, 1); }}
    .bar {{ height: 6px; width: calc(var(--progress, 0) * 100%); background: #d9532f; position: absolute; bottom: 0; left: 0; }}
    .controls {{ margin-top: 12px; display: flex; gap: 8px; align-items: center; }}
  </style>
</head>
<body>
  <div id="stage">
    <div class="eyebrow" id="scene-label">SCENE 1 · HOOK</div>
    <h1 class="headline" id="headline">{title}</h1>
    <div class="bar"></div>
  </div>
  <div class="controls">
    <button id="play-btn">Play</button>
    <input id="scrubber" type="range" min="0" max="{max_frame}" value="0" />
    <span id="frame-readout">0 / {total_frames}</span>
  </div>
  <script>
    const META = {{ fps: {fps}, totalFrames: {total_frames}, title: {title_json} }};
    const stage = document.getElementById("stage");
    const label = document.getElementById("scene-label");
    const scrubber = document.getElementById("scrubber");
    const readout = document.getElementById("frame-readout");
    let currentFrame = 0;

    function seek(frame) {{
      currentFrame = Math.max(0, Math.min(META.totalFrames - 1, Math.floor(frame)));
      const p = currentFrame / Math.max(1, META.totalFrames - 1);
      const enter = Math.min(1, currentFrame / Math.max(1, META.fps * 0.5));
      stage.style.setProperty("--progress", p.toFixed(4));
      stage.style.setProperty("--enter", enter.toFixed(4));
      if (p < 0.33) label.textContent = "SCENE 1 · HOOK";
      else if (p < 0.66) label.textContent = "SCENE 2 · CORE PROOF";
      else label.textContent = "SCENE 3 · CALL TO ACTION";
      scrubber.value = String(currentFrame);
      readout.textContent = currentFrame + " / " + META.totalFrames;
      return {{ frame: currentFrame, progress: p, scene: label.textContent }};
    }}

    window.__AA_VIDEO__ = {{
      meta() {{ return {{ ...META }}; }},
      seek(frame) {{ return seek(frame); }},
      current() {{ return currentFrame; }}
    }};

    scrubber.addEventListener("input", (e) => seek(Number(e.target.value)));
    document.getElementById("play-btn").addEventListener("click", () => {{
      let f = 0;
      const timer = setInterval(() => {{
        seek(f++);
        if (f >= META.totalFrames) clearInterval(timer);
      }}, Math.round(1000 / META.fps));
    }});
    seek(0);
  </script>
</body>
</html>
"##,
        title = cfg.title,
        title_json = serde_json::to_string(&cfg.title).unwrap_or_else(|_| "\"Video\"".to_owned()),
        w = cfg.width,
        h = cfg.height,
        fps = cfg.fps,
        total_frames = total_frames,
        max_frame = total_frames.saturating_sub(1),
    );

    let mut errors = Vec::new();
    if let Err(err) = fs::create_dir_all(&root) {
        errors.push(format!("mkdir {}: {err}", root.display()));
    } else {
        for (rel, content) in [
            ("composition.json", composition_json),
            ("index.html", index_html),
        ] {
            let dest = root.join(rel);
            if let Err(err) = fs::write(&dest, &content) {
                errors.push(format!("write {}: {err}", dest.display()));
            } else {
                evidence.push(EvidenceItem {
                    kind: "video_file".to_owned(),
                    artifact: rel.to_owned(),
                    blake3: Some(hash_bytes(content.as_bytes())),
                    summary: None,
                });
            }
        }
    }

    if errors.is_empty() {
        checks.push(CheckResult::pass("scaffold_video"));
    } else {
        checks.push(CheckResult::fail(
            "scaffold_video",
            "failed to write video files",
            errors,
        ));
    }

    EvidenceReceipt::finalize(
        "aa.video.new",
        started,
        Some(TargetInfo {
            path: root.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}
