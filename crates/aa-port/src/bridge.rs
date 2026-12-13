use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};

use serde::{Deserialize, Serialize};

use crate::diff::lock_known_diffs;
use crate::lang_registry::{
    BUILTIN_LANGUAGES, detect_installed_runtime, find_language, normalize_lang_id,
};
use crate::{PortManifest, save_manifest, unit_dir};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomLangPlugin {
    pub id: String,
    pub extensions: Vec<String>,
    pub entry_file: String,
    pub run_cmd: String,
}

/// Register a reusable custom language plugin in `.aa/port/langs/<name>.toml`.
#[must_use]
pub fn run_init_lang(
    cwd: &Path,
    name: &str,
    ext: &str,
    entry_file: &str,
    run_cmd: &str,
) -> EvidenceReceipt {
    let started = Instant::now();
    let id = normalize_lang_id(name);
    let dir = cwd.join(".aa").join("port").join("langs");
    let dest = dir.join(format!("{id}.toml"));
    let plugin = CustomLangPlugin {
        id: id.clone(),
        extensions: vec![ext.trim_start_matches('.').to_owned()],
        entry_file: entry_file.to_owned(),
        run_cmd: run_cmd.to_owned(),
    };

    let mut checks = Vec::new();
    let mut evidence = Vec::new();
    match toml::to_string_pretty(&plugin) {
        Ok(raw) => {
            if let Err(err) = fs::create_dir_all(&dir).and_then(|()| fs::write(&dest, &raw)) {
                checks.push(CheckResult::fail(
                    "write_lang_plugin",
                    err.to_string(),
                    Vec::new(),
                ));
            } else {
                checks.push(CheckResult::pass("write_lang_plugin"));
                evidence.push(EvidenceItem {
                    kind: "custom_lang_plugin".to_owned(),
                    artifact: dest.display().to_string(),
                    blake3: Some(hash_bytes(raw.as_bytes())),
                    summary: Some(format!("id={id}, ext=.{ext}, run_cmd={run_cmd}")),
                });
            }
        }
        Err(err) => checks.push(CheckResult::fail(
            "serialize_plugin",
            err.to_string(),
            Vec::new(),
        )),
    }

    EvidenceReceipt::finalize(
        "aa.port.init_lang",
        started,
        Some(TargetInfo {
            path: dest.display().to_string(),
            target_lang: Some(id),
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}

fn load_custom_lang_plugin(cwd: &Path, lang_id: &str) -> Option<CustomLangPlugin> {
    let path = cwd
        .join(".aa")
        .join("port")
        .join("langs")
        .join(format!("{lang_id}.toml"));
    let raw = fs::read_to_string(path).ok()?;
    toml::from_str(&raw).ok()
}

struct ScaffoldPlan {
    files: Vec<(String, String)>,
    default_cmd: String,
    summary: String,
}

fn build_scaffold_plan(unit: &str, lang_dir: &Path, target_lang: &str) -> ScaffoldPlan {
    let sanitized = unit.replace('-', "_");
    let dir_str = lang_dir.display();

    match target_lang {
        "rust" => ScaffoldPlan {
            files: vec![
                (
                    "Cargo.toml".to_owned(),
                    format!(
                        "[package]\nname = \"port_{sanitized}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nserde_json = \"1.0\"\n"
                    ),
                ),
                (
                    "src/main.rs".to_owned(),
                    "use std::io::{self, BufRead, Write};\n\nfn process(input: &serde_json::Value) -> serde_json::Value {\n    input.clone()\n}\n\nfn main() {\n    let stdin = io::stdin();\n    let mut stdout = io::stdout().lock();\n    for line in stdin.lock().lines().map_while(Result::ok) {\n        let trimmed = line.trim();\n        if trimmed.is_empty() { continue; }\n        let out = match serde_json::from_str::<serde_json::Value>(trimmed) {\n            Ok(val) => process(&val),\n            Err(err) => serde_json::json!({\"error\": err.to_string()}),\n        };\n        if writeln!(stdout, \"{out}\").is_err() { break; }\n    }\n}\n".to_owned(),
                ),
            ],
            default_cmd: format!("cargo run --quiet --manifest-path {dir_str}/Cargo.toml"),
            summary: "Rust JSON-over-stdio harness".to_owned(),
        },
        "go" => ScaffoldPlan {
            files: vec![
                (
                    "go.mod".to_owned(),
                    format!("module example.com/port_{sanitized}\n\ngo 1.22\n"),
                ),
                (
                    "main.go".to_owned(),
                    "package main\n\nimport (\n\t\"bufio\"\n\t\"encoding/json\"\n\t\"fmt\"\n\t\"os\"\n\t\"strings\"\n)\n\nfunc process(input any) any { return input }\n\nfunc main() {\n\ts := bufio.NewScanner(os.Stdin)\n\tfor s.Scan() {\n\t\tline := strings.TrimSpace(s.Text())\n\t\tif line == \"\" { continue }\n\t\tvar v any\n\t\tif err := json.Unmarshal([]byte(line), &v); err != nil { os.Exit(1) }\n\t\tenc, err := json.Marshal(process(v))\n\t\tif err != nil { os.Exit(1) }\n\t\tfmt.Println(string(enc))\n\t}\n}\n".to_owned(),
                ),
            ],
            default_cmd: format!("go run {dir_str}/main.go"),
            summary: "Go JSON-over-stdio harness".to_owned(),
        },
        "python" => ScaffoldPlan {
            files: vec![(
                "main.py".to_owned(),
                "import json, sys\n\ndef process(data):\n    return data\n\nfor line in sys.stdin:\n    line = line.strip()\n    if not line:\n        continue\n    print(json.dumps(process(json.loads(line))), flush=True)\n".to_owned(),
            )],
            default_cmd: format!("python3 {dir_str}/main.py"),
            summary: "Python JSON-over-stdio harness".to_owned(),
        },
        "javascript" => ScaffoldPlan {
            files: vec![(
                "main.js".to_owned(),
                "const readline = require('node:readline');\nfunction processInput(data) { return data; }\nconst rl = readline.createInterface({ input: process.stdin });\nrl.on('line', (line) => {\n  const t = line.trim();\n  if (!t) return;\n  console.log(JSON.stringify(processInput(JSON.parse(t))));\n});\n".to_owned(),
            )],
            default_cmd: format!("node {dir_str}/main.js"),
            summary: "JavaScript (Node.js) JSON-over-stdio harness".to_owned(),
        },
        "typescript" => ScaffoldPlan {
            files: vec![(
                "main.ts".to_owned(),
                "import * as readline from 'node:readline';\nfunction processInput(data: unknown): unknown { return data; }\nconst rl = readline.createInterface({ input: process.stdin });\nrl.on('line', (line: string) => {\n  const t = line.trim();\n  if (!t) return;\n  console.log(JSON.stringify(processInput(JSON.parse(t))));\n});\n".to_owned(),
            )],
            default_cmd: format!("npx --yes tsx {dir_str}/main.ts"),
            summary: "TypeScript JSON-over-stdio harness".to_owned(),
        },
        "c" => ScaffoldPlan {
            files: vec![(
                "main.c".to_owned(),
                "#include <stdio.h>\nint main(void) {\n    char buf[65536];\n    while (fgets(buf, sizeof(buf), stdin)) {\n        fputs(buf, stdout);\n    }\n    return 0;\n}\n".to_owned(),
            )],
            default_cmd: format!("cc -O2 {dir_str}/main.c -o {dir_str}/port_bin && {dir_str}/port_bin"),
            summary: "C JSON-over-stdio harness".to_owned(),
        },
        "cpp" => ScaffoldPlan {
            files: vec![(
                "main.cpp".to_owned(),
                "#include <iostream>\n#include <string>\nint main() {\n    std::string line;\n    while (std::getline(std::cin, line)) {\n        if (!line.empty()) std::cout << line << '\\n';\n    }\n    return 0;\n}\n".to_owned(),
            )],
            default_cmd: format!("c++ -O2 -std=c++20 {dir_str}/main.cpp -o {dir_str}/port_bin && {dir_str}/port_bin"),
            summary: "C++20 JSON-over-stdio harness".to_owned(),
        },
        "zig" => ScaffoldPlan {
            files: vec![(
                "main.zig".to_owned(),
                "const std = @import(\"std\");\npub fn main() !void {\n    var buf: [65536]u8 = undefined;\n    const stdin = std.io.getStdIn().reader();\n    const stdout = std.io.getStdOut().writer();\n    while (try stdin.readUntilDelimiterOrEof(&buf, '\\n')) |line| {\n        if (line.len > 0) try stdout.print(\"{s}\\n\", .{line});\n    }\n}\n".to_owned(),
            )],
            default_cmd: format!("zig run {dir_str}/main.zig"),
            summary: "Zig JSON-over-stdio harness".to_owned(),
        },
        "ruby" => ScaffoldPlan {
            files: vec![(
                "main.rb".to_owned(),
                "require 'json'\n$stdin.each_line do |line|\n  t = line.strip\n  next if t.empty?\n  puts JSON.generate(JSON.parse(t))\nend\n".to_owned(),
            )],
            default_cmd: format!("ruby {dir_str}/main.rb"),
            summary: "Ruby JSON-over-stdio harness".to_owned(),
        },
        "php" => ScaffoldPlan {
            files: vec![(
                "main.php".to_owned(),
                "<?php\nwhile (($line = fgets(STDIN)) !== false) {\n    $t = trim($line);\n    if ($t === '') continue;\n    echo json_encode(json_decode($t, true)) . \"\\n\";\n}\n".to_owned(),
            )],
            default_cmd: format!("php {dir_str}/main.php"),
            summary: "PHP JSON-over-stdio harness".to_owned(),
        },
        "lua" => ScaffoldPlan {
            files: vec![(
                "main.lua".to_owned(),
                "for line in io.lines() do\n  if #line > 0 then print(line) end\nend\n".to_owned(),
            )],
            default_cmd: format!("lua {dir_str}/main.lua"),
            summary: "Lua JSON-over-stdio harness".to_owned(),
        },
        "shell" => ScaffoldPlan {
            files: vec![(
                "main.sh".to_owned(),
                "#!/bin/sh\nwhile IFS= read -r line; do\n  [ -n \"$line\" ] && printf '%s\\n' \"$line\"\ndone\n".to_owned(),
            )],
            default_cmd: format!("sh {dir_str}/main.sh"),
            summary: "POSIX Shell JSON-over-stdio harness".to_owned(),
        },
        "java" => ScaffoldPlan {
            files: vec![(
                "Main.java".to_owned(),
                "import java.io.*;\npublic class Main {\n  public static void main(String[] args) throws Exception {\n    BufferedReader br = new BufferedReader(new InputStreamReader(System.in));\n    String line;\n    while ((line = br.readLine()) != null) {\n      if (!line.isBlank()) System.out.println(line);\n    }\n  }\n}\n".to_owned(),
            )],
            default_cmd: format!("java {dir_str}/Main.java"),
            summary: "Java JSON-over-stdio harness".to_owned(),
        },
        other => {
            let entry = find_language(other).map_or("main.txt", |p| p.entry_file);
            let default_cmd = match find_language(other) {
                Some(profile) => {
                    let bin = detect_installed_runtime(profile)
                        .unwrap_or_else(|| profile.runtime_bins.first().copied().unwrap_or("sh"));
                    format!("{bin} {dir_str}/{entry}")
                }
                None => format!("cat {dir_str}/{entry}"),
            };
            ScaffoldPlan {
                files: vec![(
                    "CONTRACT.md".to_owned(),
                    format!(
                        "# `{unit}` -> `{other}` JSON-over-stdio Contract\n\n1. Read one JSON value per line from `stdin`.\n2. Write one JSON result per line to `stdout`.\n3. Read optional `AA_PIN_CLOCK` ISO-8601 env var for deterministic time.\n4. Set `target_cmd` in `port.toml` (or pass `--target-cmd`) to execute your `{other}` implementation.\n"
                    ),
                )],
                default_cmd,
                summary: format!("Universal JSON-over-stdio contract for `{other}`"),
            }
        }
    }
}

/// List all built-in languages and detect which compilers/runtimes are available on host PATH.
#[must_use]
pub fn run_list_langs(strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut evidence = Vec::new();
    let mut installed_count = 0_usize;

    for profile in BUILTIN_LANGUAGES {
        let rt = detect_installed_runtime(profile);
        if rt.is_some() {
            installed_count += 1;
        }
        evidence.push(EvidenceItem {
            kind: "language_profile".to_owned(),
            artifact: profile.id.to_owned(),
            blake3: None,
            summary: Some(format!(
                "name={}, exts=[{}], runtime={}",
                profile.display_name,
                profile.extensions.join(","),
                rt.unwrap_or("not_installed")
            )),
        });
    }

    let mut check = CheckResult::pass("port_languages");
    check.matched = Some(installed_count);
    check.total = Some(BUILTIN_LANGUAGES.len());

    EvidenceReceipt::finalize(
        "aa.port.langs",
        started,
        None,
        vec![check],
        evidence,
        vec![
            "Any custom language name is also supported via `--to <lang> --target-cmd \"<cmd>\"`."
                .to_owned(),
        ],
        strictness,
    )
}

/// Scaffold a target bridge in ANY programming language using the universal JSON-over-stdio contract.
#[must_use]
pub fn run_bridge(
    cwd: &Path,
    unit: &str,
    from_lang: Option<&str>,
    to_lang: &str,
    source_cmd: Option<&str>,
    target_cmd_override: Option<&str>,
) -> EvidenceReceipt {
    let started = Instant::now();
    let normalized_to = normalize_lang_id(to_lang);
    let normalized_from = from_lang.map(normalize_lang_id);
    let dir = unit_dir(cwd, unit);
    let lang_dir = dir.join(&normalized_to);

    let mut checks = Vec::new();
    let mut evidence = Vec::new();
    let mut errors = Vec::new();

    if let Err(err) = fs::create_dir_all(&lang_dir) {
        errors.push(format!("mkdir {}: {err}", lang_dir.display()));
    }

    let known_diffs_path = dir.join("known-diffs.jsonl");
    let known_diffs_content = "";
    if errors.is_empty()
        && !known_diffs_path.exists()
        && let Err(err) = fs::write(&known_diffs_path, known_diffs_content)
    {
        errors.push(format!("write {}: {err}", known_diffs_path.display()));
    }
    let known_diffs_hash = lock_known_diffs(known_diffs_content);

    let custom_plugin = load_custom_lang_plugin(cwd, &normalized_to);
    let plan = build_scaffold_plan(unit, &lang_dir, &normalized_to);
    if errors.is_empty() {
        for (rel, content) in &plan.files {
            let dest = lang_dir.join(rel);
            if let Some(parent) = dest.parent()
                && let Err(err) = fs::create_dir_all(parent)
            {
                errors.push(format!("mkdir {}: {err}", parent.display()));
                continue;
            }
            if let Err(err) = fs::write(&dest, content) {
                errors.push(format!("write {}: {err}", dest.display()));
            } else {
                evidence.push(EvidenceItem {
                    kind: "bridge_file".to_owned(),
                    artifact: dest.display().to_string(),
                    blake3: Some(hash_bytes(content.as_bytes())),
                    summary: Some(plan.summary.clone()),
                });
            }
        }
    }

    let target_cmd = target_cmd_override
        .map(str::to_owned)
        .or_else(|| custom_plugin.map(|p| p.run_cmd))
        .unwrap_or(plan.default_cmd);

    let detected_source_cmd = source_cmd.map(str::to_owned).unwrap_or_else(|| {
        infer_default_source_cmd(cwd, normalized_from.as_deref().unwrap_or(""), unit)
    });

    let manifest = PortManifest {
        unit: unit.to_owned(),
        source_lang: normalized_from,
        target_lang: normalized_to.clone(),
        source_cmd: detected_source_cmd,
        target_cmd,
        pin_clock: None,
        known_diffs_blake3: known_diffs_hash,
    };

    if errors.is_empty() {
        match save_manifest(cwd, &manifest) {
            Ok(path) => {
                evidence.push(EvidenceItem {
                    kind: "port_manifest".to_owned(),
                    artifact: path.display().to_string(),
                    blake3: None,
                    summary: Some(format!("unit={unit}, to={normalized_to}")),
                });
                checks.push(CheckResult::pass("port_bridge"));
            }
            Err(err) => errors.push(err.to_string()),
        }
    }

    if !errors.is_empty() {
        checks.push(CheckResult::fail(
            "port_bridge",
            "failed to scaffold port bridge",
            errors,
        ));
    }

    EvidenceReceipt::finalize(
        "aa.port.bridge",
        started,
        Some(TargetInfo {
            path: dir.display().to_string(),
            target_lang: Some(normalized_to),
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}

fn infer_default_source_cmd(cwd: &Path, source_lang: &str, unit: &str) -> String {
    match source_lang {
        "go" => {
            let unit_cmd = cwd.join("cmd").join(unit).join("main.go");
            if unit_cmd.is_file() {
                return format!("go run ./cmd/{unit}");
            }
            if cwd.join("main.go").is_file() {
                return "go run main.go".to_owned();
            }
        }
        "python" => {
            if cwd.join(format!("{unit}.py")).is_file() {
                return format!("python3 {unit}.py");
            }
            if cwd.join("main.py").is_file() {
                return "python3 main.py".to_owned();
            }
        }
        "javascript" | "typescript" if cwd.join("index.js").is_file() => {
            return "node index.js".to_owned();
        }
        _ => {}
    }
    "cat".to_owned()
}
