use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub const EMBEDDED_SKILLS: &[(&str, &str)] = &[
    ("SKILL.md", include_str!("../../../skills/SKILL.md")),
    ("lang-rust.md", include_str!("../../../skills/lang-rust.md")),
    ("lang-go.md", include_str!("../../../skills/lang-go.md")),
    (
        "port-differential.md",
        include_str!("../../../skills/port-differential.md"),
    ),
    (
        "re-evidence.md",
        include_str!("../../../skills/re-evidence.md"),
    ),
    (
        "game-builder.md",
        include_str!("../../../skills/game-builder.md"),
    ),
    (
        "video-studio.md",
        include_str!("../../../skills/video-studio.md"),
    ),
    (
        "web-design.md",
        include_str!("../../../skills/web-design.md"),
    ),
    (
        "fast-optimize.md",
        include_str!("../../../skills/fast-optimize.md"),
    ),
    (
        "lang-polyglot.md",
        include_str!("../../../skills/lang-polyglot.md"),
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentTarget {
    All,
    Claude,
    Codex,
    Cursor,
    Gemini,
    Opencode,
    Pi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupMode {
    DryRun,
    Apply,
}

#[derive(Debug, Clone)]
struct AgentSpec {
    name: &'static str,
    target: AgentTarget,
    root_rel: &'static str,
    mcp_config_rel: &'static str,
    skills_rel: &'static str,
}

const AGENT_SPECS: &[AgentSpec] = &[
    AgentSpec {
        name: "claude",
        target: AgentTarget::Claude,
        root_rel: ".claude",
        mcp_config_rel: ".claude.json",
        skills_rel: ".claude/skills/absolutely-anything",
    },
    AgentSpec {
        name: "codex",
        target: AgentTarget::Codex,
        root_rel: ".codex",
        mcp_config_rel: ".codex/mcp.json",
        skills_rel: ".codex/skills/absolutely-anything",
    },
    AgentSpec {
        name: "cursor",
        target: AgentTarget::Cursor,
        root_rel: ".cursor",
        mcp_config_rel: ".cursor/mcp.json",
        skills_rel: ".cursor/skills/absolutely-anything",
    },
    AgentSpec {
        name: "gemini",
        target: AgentTarget::Gemini,
        root_rel: ".gemini",
        mcp_config_rel: ".gemini/settings.json",
        skills_rel: ".gemini/skills/absolutely-anything",
    },
    AgentSpec {
        name: "opencode",
        target: AgentTarget::Opencode,
        root_rel: ".config/opencode",
        mcp_config_rel: ".config/opencode/mcp.json",
        skills_rel: ".config/opencode/skills/absolutely-anything",
    },
    AgentSpec {
        name: "pi",
        target: AgentTarget::Pi,
        root_rel: ".pi",
        mcp_config_rel: ".pi/mcp.json",
        skills_rel: ".pi/skills/absolutely-anything",
    },
];

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

fn merge_mcp_server(existing_raw: Option<&str>) -> Result<String, String> {
    let mut root: Value = match existing_raw {
        Some(raw) if !raw.trim().is_empty() => {
            serde_json::from_str(raw).map_err(|e| format!("invalid JSON config: {e}"))?
        }
        _ => Value::Object(Map::new()),
    };

    let Some(obj) = root.as_object_mut() else {
        return Err("MCP config root is not a JSON object".to_owned());
    };

    let servers = obj
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(servers_obj) = servers.as_object_mut() else {
        return Err("mcpServers field is not a JSON object".to_owned());
    };

    servers_obj.insert(
        "absolutely-anything".to_owned(),
        json!({
            "command": "aa",
            "args": ["mcp", "--transport", "stdio"]
        }),
    );

    serde_json::to_string_pretty(&root).map_err(|e| format!("JSON serialize failed: {e}"))
}

#[must_use]
pub fn run_setup(target: AgentTarget, mode: SetupMode) -> EvidenceReceipt {
    let Some(home) = home_dir() else {
        return EvidenceReceipt::finalize(
            "aa.setup",
            Instant::now(),
            None,
            vec![CheckResult::fail(
                "resolve_home",
                "HOME environment variable is not set",
                Vec::new(),
            )],
            Vec::new(),
            Vec::new(),
            Strictness::Normal,
        )
        .with_env_conflict();
    };
    run_setup_in_home(&home, target, mode)
}

#[must_use]
pub fn run_setup_in_home(home: &Path, target: AgentTarget, mode: SetupMode) -> EvidenceReceipt {
    let started = Instant::now();
    let mut checks = Vec::new();
    let mut evidence = Vec::new();
    let mut matched_agents = 0_usize;

    for spec in AGENT_SPECS {
        if target != AgentTarget::All && spec.target != target {
            continue;
        }
        let agent_root = home.join(spec.root_rel);
        let config_path = home.join(spec.mcp_config_rel);
        let detected = agent_root.exists() || config_path.exists();
        if target == AgentTarget::All && !detected {
            continue;
        }
        matched_agents += 1;

        let existing = fs::read_to_string(&config_path).ok();
        match merge_mcp_server(existing.as_deref()) {
            Ok(updated) => {
                let hash = hash_bytes(updated.as_bytes());
                match mode {
                    SetupMode::DryRun => {
                        evidence.push(EvidenceItem {
                            kind: "planned_mcp_config".to_owned(),
                            artifact: config_path.display().to_string(),
                            blake3: Some(hash),
                            summary: Some(format!(
                                "{}: register mcpServers.absolutely-anything",
                                spec.name
                            )),
                        });
                    }
                    SetupMode::Apply => {
                        if let Some(parent) = config_path.parent()
                            && let Err(err) = fs::create_dir_all(parent)
                        {
                            checks.push(CheckResult::fail(
                                format!("setup_{}", spec.name),
                                format!("mkdir {}: {err}", parent.display()),
                                Vec::new(),
                            ));
                            continue;
                        }
                        if config_path.exists() {
                            let backup = config_path.with_extension("json.aa.bak");
                            if let Err(err) = fs::copy(&config_path, &backup) {
                                checks.push(CheckResult::fail(
                                    format!("setup_{}_backup", spec.name),
                                    format!("backup failed: {err}"),
                                    Vec::new(),
                                ));
                                continue;
                            }
                        }
                        if let Err(err) = fs::write(&config_path, &updated) {
                            checks.push(CheckResult::fail(
                                format!("setup_{}", spec.name),
                                format!("write {}: {err}", config_path.display()),
                                Vec::new(),
                            ));
                            continue;
                        }
                        evidence.push(EvidenceItem {
                            kind: "updated_mcp_config".to_owned(),
                            artifact: config_path.display().to_string(),
                            blake3: Some(hash),
                            summary: Some(format!("{}: registered MCP server", spec.name)),
                        });
                    }
                }
            }
            Err(err) => {
                checks.push(CheckResult::fail(
                    format!("setup_{}_mcp", spec.name),
                    err,
                    Vec::new(),
                ));
                continue;
            }
        }

        let skills_dir = home.join(spec.skills_rel);
        for (file_name, content) in EMBEDDED_SKILLS {
            let dest = skills_dir.join(file_name);
            let hash = hash_bytes(content.as_bytes());
            match mode {
                SetupMode::DryRun => {
                    evidence.push(EvidenceItem {
                        kind: "planned_skill".to_owned(),
                        artifact: dest.display().to_string(),
                        blake3: Some(hash),
                        summary: Some(format!("{}: install skill {file_name}", spec.name)),
                    });
                }
                SetupMode::Apply => {
                    if let Err(err) =
                        fs::create_dir_all(&skills_dir).and_then(|()| fs::write(&dest, content))
                    {
                        checks.push(CheckResult::fail(
                            format!("setup_{}_skill", spec.name),
                            format!("write {}: {err}", dest.display()),
                            Vec::new(),
                        ));
                    } else {
                        evidence.push(EvidenceItem {
                            kind: "installed_skill".to_owned(),
                            artifact: dest.display().to_string(),
                            blake3: Some(hash),
                            summary: None,
                        });
                    }
                }
            }
        }

        checks.push(CheckResult::pass(format!("setup_{}", spec.name)));
    }

    if matched_agents == 0 {
        checks.push(CheckResult::degraded(
            "detect_agents",
            "no coding agent config directories detected in HOME",
        ));
    }

    EvidenceReceipt::finalize(
        "aa.setup",
        started,
        Some(TargetInfo {
            path: home.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_detects_agent_without_mutating() {
        let dir = std::env::temp_dir().join(format!("aa-setup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".claude")).unwrap();

        let receipt = run_setup_in_home(&dir, AgentTarget::All, SetupMode::DryRun);
        assert_eq!(receipt.exit_code, 0);
        assert!(!dir.join(".claude.json").exists());
        assert!(!receipt.evidence.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
