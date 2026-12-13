use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;
use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcTraceMode {
    Disabled,
    Enabled,
}

#[derive(Debug, Clone)]
pub enum AsarExtractMode<'a> {
    None,
    ExtractTo(&'a Path),
}

#[derive(Debug, Clone, Serialize)]
pub struct AsarFileEntry {
    pub path: String,
    pub offset: usize,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct IpcFinding {
    pub file: String,
    pub kind: String,
    pub channel: String,
}

#[derive(Debug, Clone)]
pub struct ParsedAsar {
    pub data_offset: usize,
    pub files: Vec<AsarFileEntry>,
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<usize, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| format!("truncated ASAR header at offset {offset}"))?;
    let arr: [u8; 4] = slice
        .try_into()
        .map_err(|_| "invalid u32 slice".to_owned())?;
    Ok(u32::from_le_bytes(arr) as usize)
}

fn collect_tree(node: &Value, prefix: &str, out: &mut Vec<AsarFileEntry>) {
    let Some(files) = node.get("files").and_then(Value::as_object) else {
        return;
    };
    for (name, val) in files {
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if val.get("files").is_some() {
            collect_tree(val, &rel, out);
        } else if let (Some(offset_str), Some(size)) = (
            val.get("offset").and_then(Value::as_str),
            val.get("size").and_then(Value::as_u64),
        ) && let Ok(offset) = offset_str.parse::<usize>()
        {
            out.push(AsarFileEntry {
                path: rel,
                offset,
                size: usize::try_from(size).unwrap_or(0),
            });
        }
    }
}

/// Parse an Electron `.asar` archive header purely in Rust.
pub fn parse_asar_bytes(bytes: &[u8]) -> Result<ParsedAsar, String> {
    if bytes.len() < 16 {
        return Err("file too small to be an ASAR archive (<16 bytes)".to_owned());
    }
    let header_pickle_size = read_u32_le(bytes, 4)?;
    let string_len = read_u32_le(bytes, 12)?;
    let json_end = 16_usize
        .checked_add(string_len)
        .ok_or_else(|| "ASAR string_len overflow".to_owned())?;
    let json_bytes = bytes
        .get(16..json_end)
        .ok_or_else(|| "ASAR header JSON extends past EOF".to_owned())?;
    let header_val: Value =
        serde_json::from_slice(json_bytes).map_err(|e| format!("invalid ASAR JSON header: {e}"))?;

    let data_offset = 8_usize
        .checked_add(header_pickle_size)
        .ok_or_else(|| "ASAR data offset overflow".to_owned())?;
    let mut files = Vec::new();
    collect_tree(&header_val, "", &mut files);
    files.sort_by(|a, b| a.path.cmp(&b.path));

    Ok(ParsedAsar { data_offset, files })
}

/// Build a valid Electron `.asar` binary archive from `(relative_path, content)` pairs.
#[must_use]
pub fn build_asar_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut payload = Vec::new();
    let mut file_map = Map::new();

    for (name, data) in entries {
        let offset = payload.len();
        payload.extend_from_slice(data);
        let mut meta = Map::new();
        meta.insert("offset".to_owned(), Value::String(offset.to_string()));
        meta.insert(
            "size".to_owned(),
            Value::Number(serde_json::Number::from(data.len())),
        );
        file_map.insert((*name).to_owned(), Value::Object(meta));
    }

    let mut root = Map::new();
    root.insert("files".to_owned(), Value::Object(file_map));
    let json_bytes = serde_json::to_vec(&Value::Object(root)).unwrap_or_default();
    let string_len = u32::try_from(json_bytes.len()).unwrap_or(0);
    let aligned_str_len = (string_len + 3) & !3;
    let header_pickle_payload = aligned_str_len + 4;
    let header_pickle_size = header_pickle_payload + 4;

    let mut out = Vec::with_capacity(16 + (aligned_str_len as usize) + payload.len());
    out.extend_from_slice(&4_u32.to_le_bytes());
    out.extend_from_slice(&header_pickle_size.to_le_bytes());
    out.extend_from_slice(&header_pickle_payload.to_le_bytes());
    out.extend_from_slice(&string_len.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    let pad = (aligned_str_len - string_len) as usize;
    out.resize(out.len() + pad, 0);
    out.extend_from_slice(&payload);
    out
}

/// Trace Electron IPC channels (`ipcMain.handle/on`, `ipcRenderer.invoke/send/on`, `contextBridge`).
#[must_use]
pub fn trace_js_ipc(file_label: &str, source: &str) -> Vec<IpcFinding> {
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(Path::new(file_label)).unwrap_or_default();
    let _parsed = Parser::new(&allocator, source, source_type).parse();

    let patterns = [
        ("ipcMain.handle(", "ipcMain.handle"),
        ("ipcMain.on(", "ipcMain.on"),
        ("ipcRenderer.invoke(", "ipcRenderer.invoke"),
        ("ipcRenderer.send(", "ipcRenderer.send"),
        ("ipcRenderer.on(", "ipcRenderer.on"),
        (
            "contextBridge.exposeInMainWorld(",
            "contextBridge.exposeInMainWorld",
        ),
    ];

    let mut findings = Vec::new();
    for line in source.lines() {
        for (needle, kind) in patterns {
            if let Some(pos) = line.find(needle) {
                let rest = &line[pos + needle.len()..];
                let channel = extract_first_quoted(rest).unwrap_or_else(|| "<dynamic>".to_owned());
                findings.push(IpcFinding {
                    file: file_label.to_owned(),
                    kind: kind.to_owned(),
                    channel,
                });
            }
        }
    }
    findings
}

fn extract_first_quoted(s: &str) -> Option<String> {
    let trimmed = s.trim_start();
    let quote = trimmed.chars().next()?;
    if quote != '\'' && quote != '"' && quote != '`' {
        return None;
    }
    let after = &trimmed[1..];
    let end = after.find(quote)?;
    Some(after[..end].to_owned())
}

/// Inspect, optionally extract, and trace Electron IPC channels in an `.asar` archive.
#[must_use]
pub fn run_asar(
    asar_path: &Path,
    extract: AsarExtractMode<'_>,
    trace_ipc: IpcTraceMode,
    strictness: Strictness,
) -> EvidenceReceipt {
    let started = Instant::now();
    let bytes = match fs::read(asar_path) {
        Ok(b) => b,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.re.asar",
                started,
                Some(TargetInfo {
                    path: asar_path.display().to_string(),
                    target_lang: None,
                    content_blake3: None,
                }),
                vec![CheckResult::fail("read_asar", err.to_string(), Vec::new())],
                Vec::new(),
                Vec::new(),
                strictness,
            );
        }
    };

    let parsed = match parse_asar_bytes(&bytes) {
        Ok(p) => p,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.re.asar",
                started,
                Some(TargetInfo {
                    path: asar_path.display().to_string(),
                    target_lang: None,
                    content_blake3: Some(hash_bytes(&bytes)),
                }),
                vec![CheckResult::fail("parse_asar", err, Vec::new())],
                Vec::new(),
                Vec::new(),
                strictness,
            );
        }
    };

    let mut checks = vec![CheckResult::pass("parse_asar")];
    let mut evidence = Vec::new();
    let mut ipc_channels: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for entry in &parsed.files {
        let start = parsed.data_offset.saturating_add(entry.offset);
        let end = start.saturating_add(entry.size);
        let Some(slice) = bytes.get(start..end) else {
            continue;
        };

        if let AsarExtractMode::ExtractTo(dest_root) = extract {
            if entry.path.contains("..") || entry.path.starts_with('/') {
                checks.push(CheckResult::fail(
                    "extract_asar_safety",
                    format!("blocked unsafe path in ASAR: {}", entry.path),
                    Vec::new(),
                ));
                continue;
            }
            let out_path = dest_root.join(&entry.path);
            if let Some(parent) = out_path.parent()
                && let Err(err) = fs::create_dir_all(parent)
            {
                checks.push(CheckResult::fail(
                    "extract_asar",
                    err.to_string(),
                    Vec::new(),
                ));
                continue;
            }
            if let Err(err) = fs::write(&out_path, slice) {
                checks.push(CheckResult::fail(
                    "extract_asar",
                    err.to_string(),
                    Vec::new(),
                ));
            }
        }

        if trace_ipc == IpcTraceMode::Enabled
            && matches!(
                Path::new(&entry.path).extension().and_then(|e| e.to_str()),
                Some("js" | "mjs" | "cjs" | "ts")
            )
        {
            let src = String::from_utf8_lossy(slice);
            for f in trace_js_ipc(&entry.path, &src) {
                ipc_channels
                    .entry(f.channel)
                    .or_default()
                    .push(format!("{}:{}", f.file, f.kind));
            }
        }
    }

    evidence.push(EvidenceItem {
        kind: "asar_inventory".to_owned(),
        artifact: asar_path.display().to_string(),
        blake3: Some(hash_bytes(&bytes)),
        summary: Some(format!(
            "files={}, data_offset={}, ipc_channels={}",
            parsed.files.len(),
            parsed.data_offset,
            ipc_channels.len()
        )),
    });

    for (channel, sites) in &ipc_channels {
        evidence.push(EvidenceItem {
            kind: "ipc_channel".to_owned(),
            artifact: channel.clone(),
            blake3: None,
            summary: Some(sites.join(", ")),
        });
    }

    EvidenceReceipt::finalize(
        "aa.re.asar",
        started,
        Some(TargetInfo {
            path: asar_path.display().to_string(),
            target_lang: None,
            content_blake3: Some(hash_bytes(&bytes)),
        }),
        checks,
        evidence,
        vec![
            "Static ASAR inspection only; dynamic/obfuscated IPC channel names may appear as <dynamic>."
                .to_owned(),
        ],
        strictness,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_parses_and_traces_ipc_in_asar() {
        let js =
            b"ipcMain.handle('vault:unlock', () => {});\nipcRenderer.invoke('vault:unlock');\n";
        let asar = build_asar_bytes(&[("main.js", js)]);
        let parsed = parse_asar_bytes(&asar).unwrap();
        assert_eq!(parsed.files.len(), 1);
        assert_eq!(parsed.files[0].path, "main.js");
        let ipc = trace_js_ipc("main.js", std::str::from_utf8(js).unwrap());
        assert_eq!(ipc.len(), 2);
        assert_eq!(ipc[0].channel, "vault:unlock");
    }
}
