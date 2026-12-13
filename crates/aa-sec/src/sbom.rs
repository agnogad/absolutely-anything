use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
struct CycloneDxBom {
    #[serde(rename = "bomFormat")]
    bom_format: &'static str,
    #[serde(rename = "specVersion")]
    spec_version: &'static str,
    version: u32,
    metadata: BomMetadata,
    components: Vec<BomComponent>,
}

#[derive(Debug, Clone, Serialize)]
struct BomMetadata {
    component: BomRootComponent,
}

#[derive(Debug, Clone, Serialize)]
struct BomRootComponent {
    #[serde(rename = "type")]
    kind: &'static str,
    name: String,
}

#[derive(Debug, Clone, Serialize)]
struct BomComponent {
    #[serde(rename = "type")]
    kind: &'static str,
    name: String,
    version: String,
    purl: String,
}

/// Generate a pure-Rust CycloneDX 1.5 JSON SBOM from Cargo.lock, go.mod, package.json, and requirements.txt.
#[must_use]
pub fn run_sbom(root: &Path, out_path: Option<&Path>, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut components = Vec::new();
    let mut sources = Vec::new();

    if let Ok(text) = fs::read_to_string(root.join("Cargo.lock")) {
        let count_before = components.len();
        collect_cargo_lock(&text, &mut components);
        sources.push(format!("Cargo.lock({})", components.len() - count_before));
    }
    if let Ok(text) = fs::read_to_string(root.join("go.mod")) {
        let count_before = components.len();
        collect_go_mod(&text, &mut components);
        sources.push(format!("go.mod({})", components.len() - count_before));
    }
    if let Ok(text) = fs::read_to_string(root.join("package.json")) {
        let count_before = components.len();
        collect_package_json(&text, &mut components);
        sources.push(format!("package.json({})", components.len() - count_before));
    }
    if let Ok(text) = fs::read_to_string(root.join("requirements.txt")) {
        let count_before = components.len();
        collect_requirements_txt(&text, &mut components);
        sources.push(format!(
            "requirements.txt({})",
            components.len() - count_before
        ));
    }

    let project_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project")
        .to_string();

    let bom = CycloneDxBom {
        bom_format: "CycloneDX",
        spec_version: "1.5",
        version: 1,
        metadata: BomMetadata {
            component: BomRootComponent {
                kind: "application",
                name: project_name,
            },
        },
        components,
    };

    let mut checks = Vec::new();
    let mut evidence = Vec::new();
    let mut limitations = Vec::new();

    if sources.is_empty() {
        limitations.push(
            "No supported manifest/lockfile (Cargo.lock, go.mod, package.json, requirements.txt) found."
                .to_string(),
        );
        checks.push(CheckResult::degraded(
            "sbom_generate",
            "no supported dependency manifest found",
        ));
    } else {
        match serde_json::to_string_pretty(&bom) {
            Ok(json) => {
                let digest = hash_bytes(json.as_bytes());
                let dest = out_path
                    .map_or_else(|| root.join(".aa").join("sbom.cdx.json"), Path::to_path_buf);
                let write_res = dest
                    .parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| fs::write(&dest, &json));
                match write_res {
                    Ok(()) => {
                        checks.push(CheckResult::pass("sbom_generate"));
                        evidence.push(EvidenceItem {
                            kind: "cyclonedx_1_5".to_string(),
                            artifact: dest.display().to_string(),
                            blake3: Some(digest),
                            summary: Some(format!(
                                "components={}, sources=[{}]",
                                bom.components.len(),
                                sources.join(", ")
                            )),
                        });
                    }
                    Err(err) => {
                        checks.push(CheckResult::fail(
                            "sbom_generate",
                            format!("failed writing SBOM to {}: {err}", dest.display()),
                            Vec::new(),
                        ));
                    }
                }
            }
            Err(err) => {
                checks.push(CheckResult::fail(
                    "sbom_generate",
                    err.to_string(),
                    Vec::new(),
                ));
            }
        }
    }

    EvidenceReceipt::finalize(
        "aa.sec.sbom",
        started,
        Some(TargetInfo {
            path: root.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        limitations,
        strictness,
    )
}

fn collect_cargo_lock(text: &str, out: &mut Vec<BomComponent>) {
    let mut cur_name: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            cur_name = None;
        } else if let Some(rest) = trimmed.strip_prefix("name = ") {
            cur_name = Some(rest.trim_matches('"').to_string());
        } else if let Some(rest) = trimmed.strip_prefix("version = ")
            && let Some(name) = cur_name.take()
        {
            let version = rest.trim_matches('"').to_string();
            let purl = format!("pkg:cargo/{name}@{version}");
            out.push(BomComponent {
                kind: "library",
                name,
                version,
                purl,
            });
        }
    }
}

fn collect_go_mod(text: &str, out: &mut Vec<BomComponent>) {
    let mut in_require = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("require (") {
            in_require = true;
            continue;
        }
        if in_require && trimmed == ")" {
            in_require = false;
            continue;
        }
        let body = if in_require {
            Some(trimmed)
        } else {
            trimmed.strip_prefix("require ")
        };
        if let Some(entry) = body {
            let parts: Vec<&str> = entry.split_whitespace().collect();
            if parts.len() >= 2 && !parts[0].starts_with("//") {
                let name = parts[0].to_string();
                let version = parts[1].to_string();
                let purl = format!("pkg:golang/{name}@{version}");
                out.push(BomComponent {
                    kind: "library",
                    name,
                    version,
                    purl,
                });
            }
        }
    }
}

fn collect_package_json(text: &str, out: &mut Vec<BomComponent>) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(text) else {
        return;
    };
    for section in ["dependencies", "devDependencies"] {
        if let Some(map) = val.get(section).and_then(serde_json::Value::as_object) {
            for (name, ver) in map {
                if let Some(v) = ver.as_str() {
                    let clean_v = v.trim_start_matches(['^', '~']).to_string();
                    let purl = format!("pkg:npm/{name}@{clean_v}");
                    out.push(BomComponent {
                        kind: "library",
                        name: name.clone(),
                        version: clean_v,
                        purl,
                    });
                }
            }
        }
    }
}

fn collect_requirements_txt(text: &str, out: &mut Vec<BomComponent>) {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('-') {
            continue;
        }
        let (name, version) = if let Some((n, v)) = trimmed.split_once("==") {
            (n.trim().to_string(), v.trim().to_string())
        } else {
            (trimmed.to_string(), "unpinned".to_string())
        };
        let purl = format!("pkg:pypi/{name}@{version}");
        out.push(BomComponent {
            kind: "library",
            name,
            version,
            purl,
        });
    }
}
