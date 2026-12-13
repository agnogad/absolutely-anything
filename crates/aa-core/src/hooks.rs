use std::fs;
use std::path::Path;
use std::time::Instant;

use crate::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo};

const MANAGED_MARKER: &str = "# managed-by: absolutely-anything";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookScope {
    PreCommit,
    PrePush,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookOverwrite {
    KeepExisting,
    Force,
}

const PRE_COMMIT_SCRIPT: &str = "#!/usr/bin/env sh
# managed-by: absolutely-anything
set -e
echo \"[aa pre-commit] scanning secrets & running language audit...\"
aa sec scan
aa lang audit
";

const PRE_PUSH_SCRIPT: &str = "#!/usr/bin/env sh
# managed-by: absolutely-anything
set -e
echo \"[aa pre-push] running non-skippable language gate...\"
aa lang gate
";

/// Install deterministic `aa` git hooks (`pre-commit` and/or `pre-push`).
#[must_use]
pub fn install_hooks(
    root: &Path,
    scope: HookScope,
    overwrite: HookOverwrite,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let hooks_dir = root.join(".git").join("hooks");
    if !hooks_dir.is_dir() {
        return EvidenceReceipt::finalize(
            "aa.hooks.install",
            started,
            Some(TargetInfo {
                path: root.display().to_string(),
                target_lang: None,
                content_blake3: None,
            }),
            vec![CheckResult::fail(
                "git_hooks_dir",
                format!("not a git repository: {} not found", hooks_dir.display()),
                Vec::new(),
            )],
            Vec::new(),
            Vec::new(),
            strictness,
        );
    }

    let targets: Vec<(&str, &str)> = match scope {
        HookScope::PreCommit => vec![("pre-commit", PRE_COMMIT_SCRIPT)],
        HookScope::PrePush => vec![("pre-push", PRE_PUSH_SCRIPT)],
        HookScope::Both => vec![
            ("pre-commit", PRE_COMMIT_SCRIPT),
            ("pre-push", PRE_PUSH_SCRIPT),
        ],
    };

    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    for (name, script) in targets {
        let dest = hooks_dir.join(name);
        if dest.exists() {
            let existing = fs::read_to_string(&dest).unwrap_or_default();
            if !existing.contains(MANAGED_MARKER) && overwrite == HookOverwrite::KeepExisting {
                checks.push(CheckResult::fail(
                    format!("hook_{name}"),
                    format!(
                        "{} already exists and is not managed by aa (pass --force to overwrite)",
                        dest.display()
                    ),
                    Vec::new(),
                ));
                continue;
            }
        }
        match write_executable_hook(&dest, script) {
            Ok(()) => {
                checks.push(CheckResult::pass(format!("hook_{name}")));
                evidence.push(EvidenceItem {
                    kind: "git_hook".to_string(),
                    artifact: dest.display().to_string(),
                    blake3: Some(crate::hash_bytes(script.as_bytes())),
                    summary: Some(format!("installed {name}")),
                });
            }
            Err(err) => {
                checks.push(CheckResult::fail(
                    format!("hook_{name}"),
                    format!("failed writing {}: {err}", dest.display()),
                    Vec::new(),
                ));
            }
        }
    }

    EvidenceReceipt::finalize(
        "aa.hooks.install",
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

/// Inspect installed git hooks and report whether they are managed by `aa`.
#[must_use]
pub fn status_hooks(root: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let hooks_dir = root.join(".git").join("hooks");
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    if !hooks_dir.is_dir() {
        checks.push(CheckResult::degraded(
            "git_hooks_dir",
            "no .git/hooks directory found",
        ));
    } else {
        for name in ["pre-commit", "pre-push"] {
            let path = hooks_dir.join(name);
            if path.is_file() {
                let text = fs::read_to_string(&path).unwrap_or_default();
                let managed = text.contains(MANAGED_MARKER);
                let state = if managed {
                    "managed by aa"
                } else {
                    "custom (unmanaged)"
                };
                checks.push(CheckResult::pass(format!("hook_{name}")));
                evidence.push(EvidenceItem {
                    kind: "git_hook_status".to_string(),
                    artifact: path.display().to_string(),
                    blake3: None,
                    summary: Some(state.to_string()),
                });
            } else {
                checks.push(CheckResult::degraded(
                    format!("hook_{name}"),
                    "not installed",
                ));
            }
        }
    }

    EvidenceReceipt::finalize(
        "aa.hooks.status",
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

/// Remove only `aa`-managed git hooks, leaving custom user hooks untouched.
#[must_use]
pub fn uninstall_hooks(root: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let hooks_dir = root.join(".git").join("hooks");
    let mut checks = Vec::new();

    for name in ["pre-commit", "pre-push"] {
        let path = hooks_dir.join(name);
        if !path.is_file() {
            checks.push(CheckResult::pass(format!("hook_{name}_absent")));
            continue;
        }
        let text = fs::read_to_string(&path).unwrap_or_default();
        if !text.contains(MANAGED_MARKER) {
            checks.push(CheckResult::degraded(
                format!("hook_{name}"),
                "skipped custom hook not managed by aa",
            ));
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => checks.push(CheckResult::pass(format!("hook_{name}_removed"))),
            Err(err) => checks.push(CheckResult::fail(
                format!("hook_{name}_removed"),
                err.to_string(),
                Vec::new(),
            )),
        }
    }

    EvidenceReceipt::finalize(
        "aa.hooks.uninstall",
        started,
        Some(TargetInfo {
            path: root.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        Vec::new(),
        Vec::new(),
        strictness,
    )
}

fn write_executable_hook(path: &Path, content: &str) -> std::io::Result<()> {
    fs::write(path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(path, perms)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_status_and_uninstall_roundtrip() {
        let dir = std::env::temp_dir().join(format!("aa-hooks-test-{}", std::process::id()));
        let hooks = dir.join(".git").join("hooks");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&hooks).ok();

        let inst = install_hooks(
            &dir,
            HookScope::Both,
            HookOverwrite::KeepExisting,
            Strictness::Normal,
        );
        assert_eq!(inst.exit_code, 0);
        let st = status_hooks(&dir, Strictness::Normal);
        assert_eq!(st.exit_code, 0);
        assert_eq!(st.evidence.len(), 2);
        let un = uninstall_hooks(&dir, Strictness::Normal);
        assert_eq!(un.exit_code, 0);
        assert!(!hooks.join("pre-commit").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
