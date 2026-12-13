use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use goblin::Object;

use crate::asar::{parse_asar_bytes, trace_js_ipc};
use crate::env_build::parse_har_routes;
use crate::{ArtifactFormat, detect_format};

/// Extract interesting printable ASCII strings (URLs, API paths, IPC tokens) with file offsets.
fn extract_interesting_strings(bytes: &[u8], limit: usize) -> Vec<String> {
    let mut results = Vec::new();
    let mut start = None;

    for (idx, &b) in bytes.iter().enumerate() {
        let printable = (0x20..=0x7E).contains(&b);
        if printable {
            if start.is_none() {
                start = Some(idx);
            }
        } else if let Some(s) = start.take()
            && idx - s >= 8
            && let Ok(text) = std::str::from_utf8(&bytes[s..idx])
            && (text.contains("http://")
                || text.contains("https://")
                || text.contains("/api/")
                || text.contains("ipcMain")
                || text.contains("ipcRenderer"))
        {
            let clipped: String = text.chars().take(80).collect();
            results.push(format!("0x{s:x}:{clipped}"));
            if results.len() >= limit {
                break;
            }
        }
    }
    results
}

/// Read-only pure-Rust printable ASCII string extractor with exact hex file offsets.
#[must_use]
pub fn run_strings(
    target: &Path,
    min_len: usize,
    filter: Option<&str>,
    max_items: usize,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let bytes = match fs::read(target) {
        Ok(b) => b,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.re.strings",
                started,
                Some(TargetInfo {
                    path: target.display().to_string(),
                    target_lang: None,
                    content_blake3: None,
                }),
                vec![CheckResult::fail(
                    "read_target",
                    err.to_string(),
                    Vec::new(),
                )],
                Vec::new(),
                Vec::new(),
                strictness,
            );
        }
    };

    let hash = hash_bytes(&bytes);
    let min_l = min_len.max(4);
    let cap = max_items.clamp(1, 500);
    let mut evidence = Vec::new();
    let mut start = None;

    for (idx, &b) in bytes.iter().enumerate() {
        let printable = (0x20..=0x7E).contains(&b);
        if printable {
            if start.is_none() {
                start = Some(idx);
            }
        } else if let Some(s) = start.take()
            && idx - s >= min_l
            && let Ok(text) = std::str::from_utf8(&bytes[s..idx])
            && filter.is_none_or(|f| text.contains(f))
        {
            let clipped: String = text.chars().take(120).collect();
            evidence.push(EvidenceItem {
                kind: "ascii_string".to_owned(),
                artifact: format!("0x{s:08x}"),
                blake3: None,
                summary: Some(clipped),
            });
            if evidence.len() >= cap {
                break;
            }
        }
    }

    let mut check = CheckResult::pass("extract_ascii_strings");
    check.matched = Some(evidence.len());
    check.total = Some(cap);

    EvidenceReceipt::finalize(
        "aa.re.strings",
        started,
        Some(TargetInfo {
            path: target.display().to_string(),
            target_lang: None,
            content_blake3: Some(hash),
        }),
        vec![check],
        evidence,
        vec![format!(
            "ASCII printable strings only (min_len={min_l}, capped at {cap} items); UTF-16LE strings not decoded."
        )],
        strictness,
    )
}

/// Read-only static inspection of ELF/PE/Mach-O, ASAR, APK/ZIP, JS/TS, or HAR targets.
#[must_use]
pub fn run_inspect(target: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut checks = Vec::new();
    let mut evidence = Vec::new();
    let mut limitations =
        vec!["Static read-only inspection; target was never executed.".to_owned()];

    let bytes = match fs::read(target) {
        Ok(b) => b,
        Err(err) => {
            checks.push(CheckResult::fail(
                "read_target",
                err.to_string(),
                Vec::new(),
            ));
            return EvidenceReceipt::finalize(
                "aa.re.inspect",
                started,
                Some(TargetInfo {
                    path: target.display().to_string(),
                    target_lang: None,
                    content_blake3: None,
                }),
                checks,
                evidence,
                limitations,
                strictness,
            );
        }
    };

    let hash = hash_bytes(&bytes);
    let fmt = detect_format(target, &bytes);
    evidence.push(EvidenceItem {
        kind: "static_header".to_owned(),
        artifact: target.display().to_string(),
        blake3: Some(hash.clone()),
        summary: Some(format!(
            "format={}, size_bytes={}",
            fmt.as_str(),
            bytes.len()
        )),
    });

    match fmt {
        ArtifactFormat::Elf | ArtifactFormat::MachO | ArtifactFormat::Pe => {
            match Object::parse(&bytes) {
                Ok(Object::Elf(elf)) => {
                    checks.push(CheckResult::pass("goblin_elf_parse"));
                    let mut syms = Vec::new();
                    for sym in elf.syms.iter().chain(elf.dynsyms.iter()) {
                        if let Some(name) = elf
                            .strtab
                            .get_at(sym.st_name)
                            .or_else(|| elf.dynstrtab.get_at(sym.st_name))
                            && !name.is_empty()
                        {
                            syms.push(format!("{name}@0x{:x}", sym.st_value));
                            if syms.len() >= 30 {
                                break;
                            }
                        }
                    }
                    evidence.push(EvidenceItem {
                        kind: "elf_inventory".to_owned(),
                        artifact: target.display().to_string(),
                        blake3: None,
                        summary: Some(format!(
                            "entry=0x{:x}, sections={}, libs={}, sample_symbols=[{}]",
                            elf.entry,
                            elf.section_headers.len(),
                            elf.libraries.len(),
                            syms.join(", ")
                        )),
                    });
                    let interesting = extract_interesting_strings(&bytes, 15);
                    if !interesting.is_empty() {
                        evidence.push(EvidenceItem {
                            kind: "binary_strings".to_owned(),
                            artifact: target.display().to_string(),
                            blake3: None,
                            summary: Some(interesting.join(" | ")),
                        });
                    }
                    limitations.push(
                        "Symbol listing capped to first 30 entries; stripped binaries omit local symbols."
                            .to_owned(),
                    );
                }
                Ok(Object::Mach(mach)) => {
                    checks.push(CheckResult::pass("goblin_macho_parse"));
                    let summary = match mach {
                        goblin::mach::Mach::Binary(b) => {
                            format!("entry=0x{:x}, libs={}", b.entry, b.libs.len())
                        }
                        goblin::mach::Mach::Fat(f) => format!("fat_arches={}", f.narches),
                    };
                    evidence.push(EvidenceItem {
                        kind: "macho_inventory".to_owned(),
                        artifact: target.display().to_string(),
                        blake3: None,
                        summary: Some(summary),
                    });
                }
                Ok(Object::PE(pe)) => {
                    checks.push(CheckResult::pass("goblin_pe_parse"));
                    evidence.push(EvidenceItem {
                        kind: "pe_inventory".to_owned(),
                        artifact: target.display().to_string(),
                        blake3: None,
                        summary: Some(format!(
                            "entry=0x{:x}, sections={}, imports={}, exports={}",
                            pe.entry,
                            pe.sections.len(),
                            pe.imports.len(),
                            pe.exports.len()
                        )),
                    });
                }
                Ok(_) => {
                    checks.push(CheckResult::pass("goblin_other_parse"));
                }
                Err(err) => {
                    checks.push(CheckResult::fail(
                        "goblin_parse",
                        err.to_string(),
                        Vec::new(),
                    ));
                }
            }
        }
        ArtifactFormat::Asar => match parse_asar_bytes(&bytes) {
            Ok(parsed) => {
                checks.push(CheckResult::pass("asar_parse"));
                let mut ipc_count = 0_usize;
                for entry in &parsed.files {
                    let start = parsed.data_offset.saturating_add(entry.offset);
                    let end = start.saturating_add(entry.size);
                    if let Some(slice) = bytes.get(start..end) {
                        let src = String::from_utf8_lossy(slice);
                        ipc_count += trace_js_ipc(&entry.path, &src).len();
                    }
                }
                evidence.push(EvidenceItem {
                    kind: "asar_summary".to_owned(),
                    artifact: target.display().to_string(),
                    blake3: None,
                    summary: Some(format!(
                        "files={}, ipc_refs={ipc_count}",
                        parsed.files.len()
                    )),
                });
            }
            Err(err) => checks.push(CheckResult::fail("asar_parse", err, Vec::new())),
        },
        ArtifactFormat::ZipOrApk => match zip::ZipArchive::new(Cursor::new(&bytes)) {
            Ok(archive) => {
                checks.push(CheckResult::pass("zip_parse"));
                evidence.push(EvidenceItem {
                    kind: "zip_inventory".to_owned(),
                    artifact: target.display().to_string(),
                    blake3: None,
                    summary: Some(format!("entries={}", archive.len())),
                });
            }
            Err(err) => checks.push(CheckResult::fail("zip_parse", err.to_string(), Vec::new())),
        },
        ArtifactFormat::Har => match parse_har_routes(&String::from_utf8_lossy(&bytes)) {
            Ok(routes) => {
                checks.push(CheckResult::pass("har_parse"));
                evidence.push(EvidenceItem {
                    kind: "har_inventory".to_owned(),
                    artifact: target.display().to_string(),
                    blake3: None,
                    summary: Some(format!("recorded_routes={}", routes.len())),
                });
            }
            Err(err) => checks.push(CheckResult::fail("har_parse", err, Vec::new())),
        },
        ArtifactFormat::JavaScript => {
            let src = String::from_utf8_lossy(&bytes);
            let ipc = trace_js_ipc(&target.display().to_string(), &src);
            checks.push(CheckResult::pass("js_static_inspect"));
            evidence.push(EvidenceItem {
                kind: "js_ipc_summary".to_owned(),
                artifact: target.display().to_string(),
                blake3: None,
                summary: Some(format!("ipc_findings={}", ipc.len())),
            });
        }
        ArtifactFormat::Wasm | ArtifactFormat::Unknown => {
            checks.push(CheckResult::pass("static_format_detect"));
            limitations.push(
                "Deep symbol decoding for this format requires an external provider.".to_owned(),
            );
        }
    }

    EvidenceReceipt::finalize(
        "aa.re.inspect",
        started,
        Some(TargetInfo {
            path: target.display().to_string(),
            target_lang: None,
            content_blake3: Some(hash),
        }),
        checks,
        evidence,
        limitations,
        strictness,
    )
}
