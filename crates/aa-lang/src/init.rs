use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};

use crate::templates;
use crate::templates_extra;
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

    let Some(detected) = lang else {
        checks.push(CheckResult::fail(
            "detect_language",
            "could not detect project language; pass --lang <lang>",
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
    };

    let files = templates_extra::init_files_for_lang(detected);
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
            target_lang: Some(detected.as_str().to_owned()),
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

    let mut files: Vec<(String, String)> = templates_extra::init_files_for_lang(lang)
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();

    let pkg = name.replace('-', "_");
    match lang {
        Lang::Rust => {
            files.push((
                "Cargo.toml".to_owned(),
                templates::rust_cargo_toml(name, kind),
            ));
            files.push((".gitignore".to_owned(), "/target\n".to_owned()));
            match kind {
                ProjectKind::Lib => files.push((
                    "src/lib.rs".to_owned(),
                    "#[must_use]\npub const fn add(a: i64, b: i64) -> i64 {\n    a + b\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn adds_numbers() {\n        assert_eq!(add(2, 3), 5);\n    }\n}\n".to_owned(),
                )),
                ProjectKind::Cli | ProjectKind::Service => files.push((
                    "src/main.rs".to_owned(),
                    format!("fn main() {{\n    println!(\"{name} ready\");\n}}\n"),
                )),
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
            files.push((".gitignore".to_owned(), "bin/\n".to_owned()));
            match kind {
                ProjectKind::Lib => {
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
        Lang::Python => {
            files.push((
                ".gitignore".to_owned(),
                "__pycache__/\n.pytest_cache/\n.ruff_cache/\n".to_owned(),
            ));
            files.push((
                format!("src/{pkg}/__init__.py"),
                "def add(a: int, b: int) -> int:\n    return a + b\n".to_owned(),
            ));
            files.push((
                format!("tests/test_{pkg}.py"),
                format!("from src.{pkg} import add\n\ndef test_add() -> None:\n    assert add(2, 3) == 5\n"),
            ));
        }
        Lang::TypeScript => {
            files.push((
                "package.json".to_owned(),
                format!("{{\"name\":\"{name}\",\"version\":\"0.1.0\",\"type\":\"module\",\"scripts\":{{\"check\":\"tsc --noEmit\"}}}}\n"),
            ));
            files.push((
                "src/index.ts".to_owned(),
                "export function add(a: number, b: number): number {\n  return a + b;\n}\n"
                    .to_owned(),
            ));
        }
        Lang::JavaScript => {
            files.push((
                "package.json".to_owned(),
                format!("{{\"name\":\"{name}\",\"version\":\"0.1.0\",\"type\":\"module\"}}\n"),
            ));
            files.push((
                "src/index.js".to_owned(),
                "export function add(a, b) {\n  return a + b;\n}\n".to_owned(),
            ));
        }
        Lang::Cpp => {
            files.push((
                "CMakeLists.txt".to_owned(),
                format!("cmake_minimum_required(VERSION 3.20)\nproject({pkg} CXX)\nset(CMAKE_CXX_STANDARD 20)\nadd_executable({pkg} src/main.cpp)\n"),
            ));
            files.push((
                "src/main.cpp".to_owned(),
                format!("#include <iostream>\nint main() {{\n    std::cout << \"{name} ready\\n\";\n    return 0;\n}}\n"),
            ));
        }
        Lang::Zig => {
            files.push((
                "build.zig".to_owned(),
                format!("const std = @import(\"std\");\npub fn build(b: *std.Build) void {{\n    const exe = b.addExecutable(.{{ .name = \"{name}\", .root_source_file = b.path(\"src/main.zig\"), .target = b.standardTargetOptions(.{{}}), .optimize = b.standardOptimizeOption(.{{}}) }});\n    b.installArtifact(exe);\n}}\n"),
            ));
            files.push((
                "src/main.zig".to_owned(),
                "const std = @import(\"std\");\npub fn add(a: i64, b: i64) i64 { return a + b; }\ntest \"add\" { try std.testing.expectEqual(@as(i64, 5), add(2, 3)); }\n".to_owned(),
            ));
        }
        Lang::Java => {
            files.push((
                "pom.xml".to_owned(),
                format!("<project><modelVersion>4.0.0</modelVersion><groupId>com.example</groupId><artifactId>{name}</artifactId><version>0.1.0</version></project>\n"),
            ));
            files.push((
                "src/main/java/Main.java".to_owned(),
                "public final class Main {\n  public static int add(int a, int b) { return a + b; }\n}\n".to_owned(),
            ));
        }
        Lang::Kotlin => {
            files.push((
                "build.gradle.kts".to_owned(),
                "plugins { kotlin(\"jvm\") version \"2.0.0\" }\n".to_owned(),
            ));
            files.push((
                "src/main/kotlin/Main.kt".to_owned(),
                "fun add(a: Int, b: Int): Int = a + b\n".to_owned(),
            ));
        }
        Lang::CSharp => {
            files.push((
                format!("{name}.csproj"),
                "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net8.0</TargetFramework><Nullable>enable</Nullable></PropertyGroup></Project>\n".to_owned(),
            ));
            files.push((
                "Program.cs".to_owned(),
                "public static class App { public static int Add(int a, int b) => a + b; }\n"
                    .to_owned(),
            ));
        }
        Lang::Ruby => {
            files.push((
                "Gemfile".to_owned(),
                "source 'https://rubygems.org'\n".to_owned(),
            ));
            files.push((
                format!("lib/{pkg}.rb"),
                "module App\n  def self.add(a, b)\n    a + b\n  end\nend\n".to_owned(),
            ));
        }
        Lang::Php => {
            files.push((
                "composer.json".to_owned(),
                format!("{{\"name\":\"example/{name}\",\"require\":{{\"php\":\">=8.2\"}}}}\n"),
            ));
            files.push(("src/App.php".to_owned(), "<?php\ndeclare(strict_types=1);\nfunction add(int $a, int $b): int { return $a + $b; }\n".to_owned()));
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
