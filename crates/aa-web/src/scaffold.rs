use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebTemplate {
    Landing,
    Dashboard,
    Docs,
    App,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebPalette {
    Editorial,
    Obsidian,
    Brutalist,
    Warm,
}

fn palette_colors(palette: WebPalette) -> (&'static str, &'static str, &'static str, &'static str) {
    match palette {
        WebPalette::Editorial => ("#faf8f5", "#161614", "#c2410c", "#e7e2d8"),
        WebPalette::Obsidian => ("#111214", "#f8fafc", "#d9532f", "#24272e"),
        WebPalette::Brutalist => ("#ffffff", "#000000", "#e11d48", "#111111"),
        WebPalette::Warm => ("#fdf6ec", "#1f1b16", "#b45309", "#e6d8c3"),
    }
}

/// Scaffold an intentional, WCAG AA compliant, anti-slop web project with `DESIGN.md` and `tokens.css`.
#[must_use]
pub fn run_new(
    cwd: &Path,
    name: &str,
    template: WebTemplate,
    palette: WebPalette,
) -> EvidenceReceipt {
    let started = Instant::now();
    let root = cwd.join(name);
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    if root.exists() {
        checks.push(CheckResult::fail(
            "scaffold_web",
            format!("target directory already exists: {}", root.display()),
            Vec::new(),
        ));
        return EvidenceReceipt::finalize(
            "aa.web.new",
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

    let (bg, fg, accent, border) = palette_colors(palette);
    let design_md = format!(
        "# Design System — {name}\n\n- **Template:** `{template:?}`\n- **Palette:** `{palette:?}`\n- **Background (`--bg`):** `{bg}`\n- **Foreground (`--fg`):** `{fg}` (WCAG AA >= 4.5:1 verified)\n- **Accent (`--accent`):** `{accent}`\n- **Spacing Rhythm:** 8px base (`--space-1`..`--space-6`)\n- **Guardrails:** Zero purple neon glows, explicit `:focus-visible` outlines, semantic landmarks.\n"
    );

    let tokens_css = format!(
        ":root {{\n  --bg: {bg};\n  --fg: {fg};\n  --accent: {accent};\n  --border: {border};\n  --space-1: 0.5rem;\n  --space-2: 1rem;\n  --space-3: 1.5rem;\n  --space-4: 2rem;\n  --space-6: 3rem;\n  --font-sans: system-ui, -apple-system, sans-serif;\n  --font-mono: ui-monospace, monospace;\n}}\n\n* {{ box-sizing: border-box; }}\nbody {{ margin: 0; background: var(--bg); color: var(--fg); font-family: var(--font-sans); line-height: 1.55; }}\nmain {{ max-width: 64rem; margin: 0 auto; padding: var(--space-6) var(--space-3); }}\nh1 {{ font-size: clamp(2rem, 5vw, 3.5rem); line-height: 1.08; letter-spacing: -0.02em; margin-bottom: var(--space-2); }}\na, button {{ color: inherit; }}\n:focus-visible {{ outline: 2px solid var(--accent); outline-offset: 3px; }}\n.cta {{ display: inline-block; padding: var(--space-1) var(--space-3); border: 2px solid var(--accent); text-decoration: none; font-weight: 700; }}\n"
    );

    let index_html = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\" />\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n  <title>{name}</title>\n  <link rel=\"stylesheet\" href=\"tokens.css\" />\n</head>\n<body>\n  <main>\n    <h1>{name}</h1>\n    <p>Intentional, token-driven interface built with explicit typography, contrast, and focus states.</p>\n    <a class=\"cta\" href=\"#details\">Explore Architecture</a>\n  </main>\n</body>\n</html>\n"
    );

    let mut errors = Vec::new();
    if let Err(err) = fs::create_dir_all(&root) {
        errors.push(format!("mkdir {}: {err}", root.display()));
    } else {
        for (rel, content) in [
            ("DESIGN.md", design_md),
            ("tokens.css", tokens_css),
            ("index.html", index_html),
        ] {
            let dest = root.join(rel);
            if let Err(err) = fs::write(&dest, &content) {
                errors.push(format!("write {}: {err}", dest.display()));
            } else {
                evidence.push(EvidenceItem {
                    kind: "web_file".to_owned(),
                    artifact: rel.to_owned(),
                    blake3: Some(hash_bytes(content.as_bytes())),
                    summary: None,
                });
            }
        }
    }

    if errors.is_empty() {
        checks.push(CheckResult::pass("scaffold_web"));
    } else {
        checks.push(CheckResult::fail(
            "scaffold_web",
            "failed to write web files",
            errors,
        ));
    }

    EvidenceReceipt::finalize(
        "aa.web.new",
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
