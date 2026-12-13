use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameTemplate {
    Simulation,
    Puzzle,
    Card,
    Strategy,
    SpriteStack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameStyle {
    Minimal,
    Comic,
    Pixel,
}

fn style_palette(style: GameStyle) -> (&'static str, &'static str, &'static str, &'static str) {
    match style {
        GameStyle::Minimal => ("#0f172a", "#1e293b", "#38bdf8", "#4ade80"),
        GameStyle::Comic => ("#fef3c7", "#ffffff", "#f97316", "#16a34a"),
        GameStyle::Pixel => ("#111827", "#1f2937", "#a855f7", "#22c55e"),
    }
}

/// Scaffold a self-contained HTML5/Canvas playable game with `rules.json` and `window.__AA_ENV__`.
#[must_use]
pub fn run_new(
    cwd: &Path,
    name: &str,
    topic: &str,
    template: GameTemplate,
    style: GameStyle,
) -> EvidenceReceipt {
    let started = Instant::now();
    let root = cwd.join(name);
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    if root.exists() {
        checks.push(CheckResult::fail(
            "scaffold_game",
            format!("target directory already exists: {}", root.display()),
            Vec::new(),
        ));
        return EvidenceReceipt::finalize(
            "aa.game.new",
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

    let (bg, panel, accent, win_color) = style_palette(style);
    let text_color = if style == GameStyle::Comic {
        "#111827"
    } else {
        "#f8fafc"
    };
    let win_score = match template {
        GameTemplate::Simulation => 5,
        GameTemplate::Puzzle => 4,
        GameTemplate::Card => 6,
        GameTemplate::Strategy => 8,
        GameTemplate::SpriteStack => 5,
    };

    let rules_json = serde_json::to_string_pretty(&serde_json::json!({
        "name": name,
        "topic": topic,
        "template": template,
        "style": style,
        "win_score": win_score,
        "max_steps": 20,
        "actions": ["advance", "hold", "reset"]
    }))
    .unwrap_or_else(|_| "{}".to_owned());

    let is_sprite_stack = template == GameTemplate::SpriteStack;
    let render_snippet = if is_sprite_stack {
        format!(
            r##"      ctx.fillStyle = "{panel}";
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      // 2.5D Sprite-Stacking voxel renderer (inspired by danielwh2/sprite-stacking)
      const layers = 8 + state.score * 2;
      const angle = state.steps * 0.35;
      const cx = canvas.width / 2;
      const cy = canvas.height / 2 + 24;
      for (let z = 0; z < layers; z++) {{
        ctx.save();
        ctx.translate(cx, cy - z * 4);
        ctx.rotate(angle);
        ctx.fillStyle = z === layers - 1 ? (state.won ? "{win_color}" : "{accent}") : (z % 2 === 0 ? "#334155" : "#475569");
        ctx.fillRect(-36, -24, 72, 48);
        ctx.strokeStyle = "#0f172a";
        ctx.strokeRect(-36, -24, 72, 48);
        ctx.restore();
      }}
      ctx.fillStyle = "{text_color}";
      ctx.font = "14px monospace";
      ctx.fillText("2.5D sprite-stack layers=" + layers + " score=" + state.score + "/" + state.winScore, 16, 28);
      hud.textContent = JSON.stringify(state);"##
        )
    } else {
        format!(
            r##"      ctx.fillStyle = "{panel}";
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.fillStyle = state.won ? "{win_color}" : "{accent}";
      const barWidth = Math.min(440, Math.round((state.score / state.winScore) * 420) + 20);
      ctx.fillRect(20, 100, barWidth, 40);
      ctx.fillStyle = "{text_color}";
      ctx.font = "16px monospace";
      ctx.fillText("score=" + state.score + "/" + state.winScore + " steps=" + state.steps, 20, 60);
      hud.textContent = JSON.stringify(state);"##
        )
    };

    let index_html = format!(
        r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{name} — {topic}</title>
  <style>
    body {{ font-family: system-ui, sans-serif; margin: 2rem; background: {bg}; color: {text_color}; }}
    canvas {{ border: 2px solid {accent}; background: {panel}; display: block; margin: 1rem 0; border-radius: 6px; }}
    button {{ padding: 0.5rem 1rem; margin-right: 0.5rem; cursor: pointer; font-weight: 600; }}
  </style>
</head>
<body>
  <h1>{name}</h1>
  <p>Topic: <strong>{topic}</strong></p>
  <canvas id="stage" width="480" height="240"></canvas>
  <div>
    <button id="step-btn">Advance (+1)</button>
    <button id="hold-btn">Hold</button>
    <button id="reset-btn">Reset</button>
  </div>
  <pre id="hud"></pre>
  <script>
    const state = {{ score: 0, steps: 0, done: false, won: false, winScore: {win_score}, maxSteps: 20 }};
    const canvas = document.getElementById("stage");
    const ctx = canvas.getContext("2d");
    const hud = document.getElementById("hud");

    function render() {{
{render_snippet}
    }}

    window.__AA_ENV__ = {{
      actions() {{ return ["advance", "hold", "reset"]; }},
      reset() {{
        state.score = 0; state.steps = 0; state.done = false; state.won = false;
        render();
        return {{ ...state }};
      }},
      step(action) {{
        if (action === "reset") return this.reset();
        if (!state.done) {{
          state.steps += 1;
          if (action === "advance") state.score += 1;
          if (state.score >= state.winScore) {{ state.done = true; state.won = true; }}
          else if (state.steps >= state.maxSteps) {{ state.done = true; state.won = false; }}
        }}
        render();
        return {{ ...state }};
      }},
      observe() {{ return {{ ...state }}; }}
    }};

    document.getElementById("step-btn").addEventListener("click", () => window.__AA_ENV__.step("advance"));
    document.getElementById("hold-btn").addEventListener("click", () => window.__AA_ENV__.step("hold"));
    document.getElementById("reset-btn").addEventListener("click", () => window.__AA_ENV__.reset());
    render();
  </script>
</body>
</html>
"##
    );

    let files = [("rules.json", rules_json), ("index.html", index_html)];
    let mut errors = Vec::new();
    if let Err(err) = fs::create_dir_all(&root) {
        errors.push(format!("mkdir {}: {err}", root.display()));
    } else {
        for (rel, content) in &files {
            let dest = root.join(rel);
            if let Err(err) = fs::write(&dest, content) {
                errors.push(format!("write {}: {err}", dest.display()));
            } else {
                evidence.push(EvidenceItem {
                    kind: "created_file".to_owned(),
                    artifact: (*rel).to_owned(),
                    blake3: Some(hash_bytes(content.as_bytes())),
                    summary: None,
                });
            }
        }
    }

    if errors.is_empty() {
        checks.push(CheckResult::pass("scaffold_game"));
    } else {
        checks.push(CheckResult::fail(
            "scaffold_game",
            "failed to write game files",
            errors,
        ));
    }

    EvidenceReceipt::finalize(
        "aa.game.new",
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
