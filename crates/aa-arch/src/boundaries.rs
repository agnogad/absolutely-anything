use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct ArchConfig {
    #[serde(default)]
    rules: Vec<BoundaryRule>,
}

#[derive(Debug, Deserialize)]
struct BoundaryRule {
    from: String,
    forbid: Vec<String>,
}

/// Enforce architectural layer boundaries defined in `.aa/arch.toml` (or default Rust core-layer check).
#[must_use]
pub fn run_boundaries(
    root: &Path,
    config_path: Option<&Path>,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let cfg_file =
        config_path.map_or_else(|| root.join(".aa").join("arch.toml"), Path::to_path_buf);

    let rules = if cfg_file.is_file() {
        match fs::read_to_string(&cfg_file)
            .ok()
            .and_then(|s| toml::from_str::<ArchConfig>(&s).ok())
        {
            Some(cfg) => cfg.rules,
            None => {
                return EvidenceReceipt::finalize(
                    "aa.arch.boundaries",
                    started,
                    Some(TargetInfo {
                        path: root.display().to_string(),
                        target_lang: None,
                        content_blake3: None,
                    }),
                    vec![CheckResult::fail(
                        "parse_arch_config",
                        format!("invalid TOML in {}", cfg_file.display()),
                        Vec::new(),
                    )],
                    Vec::new(),
                    Vec::new(),
                    strictness,
                );
            }
        }
    } else {
        // Default built-in invariant: core/domain packages must not import CLI entrypoints.
        vec![BoundaryRule {
            from: "crates/aa-core".to_string(),
            forbid: vec!["aa-cli".to_string(), "aa-mcp".to_string()],
        }]
    };

    let mut violations = Vec::new();
    for rule in &rules {
        let scope = root.join(&rule.from);
        if !scope.exists() {
            continue;
        }
        check_scope(root, &scope, &rule.forbid, &mut violations);
    }

    let mut checks = Vec::new();
    if violations.is_empty() {
        checks.push(CheckResult::pass("arch_boundaries"));
    } else {
        checks.push(CheckResult::fail(
            "arch_boundaries",
            format!("{} architectural boundary violation(s)", violations.len()),
            violations,
        ));
    }

    let evidence = vec![EvidenceItem {
        kind: "arch_boundaries_summary".to_string(),
        artifact: cfg_file.display().to_string(),
        blake3: None,
        summary: Some(format!("rules_evaluated={}", rules.len())),
    }];

    EvidenceReceipt::finalize(
        "aa.arch.boundaries",
        started,
        Some(TargetInfo {
            path: root.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}

fn check_scope(root: &Path, dir: &Path, forbid: &[String], violations: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            check_scope(root, &path, forbid, violations);
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        for (idx, line) in content.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") || trimmed.starts_with('#') {
                continue;
            }
            for banned in forbid {
                let banned_ident = banned.replace('-', "_");
                if (trimmed.contains(banned) || trimmed.contains(&banned_ident))
                    && (trimmed.contains("use ")
                        || trimmed.contains("import ")
                        || trimmed.contains("require(")
                        || rel.ends_with("Cargo.toml"))
                {
                    violations.push(format!(
                        "{rel}:{}: [ARCH_BOUNDARY] forbidden dependency `{banned}`",
                        idx + 1
                    ));
                }
            }
        }
    }
}
