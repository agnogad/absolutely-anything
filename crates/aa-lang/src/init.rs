use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};

use crate::templates;
use crate::{ApplyMode, Lang, ProjectKind, detect_lang};

fn write_if_missing(
    root: &Path,
    rel: &str,
    content: &str,
    mode: ApplyMode,
    evidence: &mut Vec<EvidenceItem>,
) -> Result<(), String> {
    let dest = root.join(rel);
    if dest.exists() {
        evidence.push(EvidenceItem {
            kind: "skipped_existing".to_owned(),
            artifact: rel.to_owned(),
            blake3: None,
            summary: Some("preserved existing file".to_owned()),
        });
        return Ok(());
    }

    match mode {
        ApplyMode::DryRun => {
            evidence.push(EvidenceItem {
                kind: "planned_create".to_owned(),
                artifact: rel.to_owned(),
                blake3: Some(hash_bytes(content.as_bytes())),
                summary: Some("would create file".to_owned()),
            });
            Ok(())
        }
        ApplyMode::Apply => {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
            }
            fs::write(&dest, content).map_err(|e| format!("write {}: {e}", dest.display()))?;
            evidence.push(EvidenceItem {
                kind: "created_file".to_owned(),
                artifact: rel.to_owned(),
                blake3: Some(hash_bytes(content.as_bytes())),
                summary: None,
            });
            Ok(())
        }
    }
}

#[must_use]
pub fn run_init(cwd: &Path, explicit_lang: Option<Lang>, mode: ApplyMode) -> EvidenceReceipt {
    let started = Instant::now();
    let lang = explicit_lang.or_else(|| detect_lang(cwd));
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    let files: Vec<(&str, &str)> = match lang {
        Some(Lang::Rust) => vec![
            ("clippy.toml", templates::RUST_CLIPPY_TOML),
            ("deny.toml", templates::RUST_DENY_TOML),
            ("justfile", templates::RUST_JUSTFILE),
            (".github/workflows/ci.yml", templates::RUST_CI_YML),
        ],
        Some(Lang::Go) => vec![
            (".golangci.yml", templates::GO_GOLANGCI_YML),
            ("justfile", templates::GO_JUSTFILE),
            (".github/workflows/ci.yml", templates::GO_CI_YML),
        ],
        None => {
            checks.push(CheckResult::fail(
                "detect_language",
                "could not detect Rust or Go repo; pass --lang rust|go",
                Vec::new(),
            ));
            return EvidenceReceipt::finalize(
                "aa.lang.init",
                started,
                Some(TargetInfo {
                    path: cwd.display().to_string(),
                    target_lang: None,
                    content_blake3: None,
                }),
                checks,
                evidence,
                Vec::new(),
                Strictness::Normal,
            );
        }
    };

    let mut errors = Vec::new();
    for (rel, content) in files {
        if let Err(err) = write_if_missing(cwd, rel, content, mode, &mut evidence) {
            errors.push(err);
        }
    }

    if errors.is_empty() {
        checks.push(CheckResult::pass("retrofit_configs"));
    } else {
        checks.push(CheckResult::fail(
            "retrofit_configs",
            "failed to write one or more config files",
            errors,
        ));
    }

    EvidenceReceipt::finalize(
        "aa.lang.init",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: lang.map(|l| l.as_str().to_owned()),
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}

#[must_use]
pub fn run_new(cwd: &Path, kind: ProjectKind, name: &str, lang: Lang) -> EvidenceReceipt {
    let started = Instant::now();
    let root = cwd.join(name);
    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    if root.exists() {
        checks.push(CheckResult::fail(
            "scaffold_target",
            format!("target directory already exists: {}", root.display()),
            Vec::new(),
        ));
        return EvidenceReceipt::finalize(
            "aa.lang.new",
            started,
            Some(TargetInfo {
                path: root.display().to_string(),
                target_lang: Some(lang.as_str().to_owned()),
                content_blake3: None,
            }),
            checks,
            evidence,
            Vec::new(),
            Strictness::Normal,
        );
    }

    let mut files: Vec<(String, String)> = Vec::new();
    match lang {
        Lang::Rust => {
            files.push((
                "Cargo.toml".to_owned(),
                templates::rust_cargo_toml(name, kind),
            ));
            files.push((
                "clippy.toml".to_owned(),
                templates::RUST_CLIPPY_TOML.to_owned(),
            ));
            files.push(("deny.toml".to_owned(), templates::RUST_DENY_TOML.to_owned()));
            files.push(("justfile".to_owned(), templates::RUST_JUSTFILE.to_owned()));
            files.push((
                ".github/workflows/ci.yml".to_owned(),
                templates::RUST_CI_YML.to_owned(),
            ));
            files.push((".gitignore".to_owned(), "/target\n".to_owned()));
            match kind {
                ProjectKind::Lib => {
                    files.push((
                        "src/lib.rs".to_owned(),
                        "#[must_use]\npub const fn add(a: i64, b: i64) -> i64 {\n    a + b\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn adds_numbers() {\n        assert_eq!(add(2, 3), 5);\n    }\n}\n".to_owned(),
                    ));
                }
                ProjectKind::Cli | ProjectKind::Service => {
                    files.push((
                        "src/main.rs".to_owned(),
                        format!("fn main() {{\n    println!(\"{name} ready\");\n}}\n"),
                    ));
                }
                ProjectKind::Workspace => {
                    files.push((
                        format!("crates/{name}/Cargo.toml"),
                        format!("[package]\nname = \"{name}\"\nversion.workspace = true\nedition.workspace = true\nlicense.workspace = true\n\n[lints]\nworkspace = true\n"),
                    ));
                    files.push((
                        format!("crates/{name}/src/main.rs"),
                        format!("fn main() {{\n    println!(\"{name} workspace ready\");\n}}\n"),
                    ));
                }
            }
        }
        Lang::Go => {
            files.push(("go.mod".to_owned(), templates::go_mod(name)));
            files.push((
                ".golangci.yml".to_owned(),
                templates::GO_GOLANGCI_YML.to_owned(),
            ));
            files.push(("justfile".to_owned(), templates::GO_JUSTFILE.to_owned()));
            files.push((
                ".github/workflows/ci.yml".to_owned(),
                templates::GO_CI_YML.to_owned(),
            ));
            files.push((".gitignore".to_owned(), "bin/\n".to_owned()));
            match kind {
                ProjectKind::Lib => {
                    let pkg = name.replace('-', "_");
                    files.push((
                        format!("{pkg}.go"),
                        format!("// Package {pkg} provides starter utilities.\npackage {pkg}\n\n// Add returns the sum of a and b.\nfunc Add(a, b int) int {{\n\treturn a + b\n}}\n"),
                    ));
                    files.push((
                        format!("{pkg}_test.go"),
                        format!("package {pkg}\n\nimport \"testing\"\n\nfunc TestAdd(t *testing.T) {{\n\tif got := Add(2, 3); got != 5 {{\n\t\tt.Fatalf(\"got %d, want 5\", got)\n\t}}\n}}\n"),
                    ));
                }
                ProjectKind::Cli | ProjectKind::Service | ProjectKind::Workspace => {
                    files.push((
                        format!("cmd/{name}/main.go"),
                        format!("// Command {name} is the main entrypoint.\npackage main\n\nimport \"fmt\"\n\nfunc main() {{\n\tfmt.Println(\"{name} ready\")\n}}\n"),
                    ));
                    files.push((
                        format!("cmd/{name}/main_test.go"),
                        "package main\n\nimport \"testing\"\n\nfunc TestSmoke(t *testing.T) {\n\tt.Log(\"smoke ok\")\n}\n".to_owned(),
                    ));
                }
            }
        }
    }

    let mut errors = Vec::new();
    for (rel, content) in &files {
        if let Err(err) = write_if_missing(&root, rel, content, ApplyMode::Apply, &mut evidence) {
            errors.push(err);
        }
    }

    if errors.is_empty() {
        checks.push(CheckResult::pass("scaffold_project"));
    } else {
        checks.push(CheckResult::fail(
            "scaffold_project",
            "failed to scaffold project files",
            errors,
        ));
    }

    EvidenceReceipt::finalize(
        "aa.lang.new",
        started,
        Some(TargetInfo {
            path: root.display().to_string(),
            target_lang: Some(lang.as_str().to_owned()),
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}
