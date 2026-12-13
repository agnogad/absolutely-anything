use std::io::{BufRead, Write};
use std::sync::Arc;

use aa_core::EvidenceReceipt;
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Debug, Deserialize)]
struct RpcRequest {
    #[allow(dead_code, reason = "validated as JSON-RPC 2.0 field on wire")]
    jsonrpc: String,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct RpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<RpcError>,
}

#[derive(Debug, Serialize)]
struct RpcError {
    code: i32,
    message: String,
}

#[must_use]
pub fn tool_definitions() -> Value {
    json!({
        "tools": [
            {
                "name": "aa_doctor",
                "description": "Inspect host toolchains and detect environment conflicts across domains.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "domain": { "type": "string", "enum": ["all", "lang", "port", "re", "game"] },
                        "cwd": { "type": "string" },
                        "strict": { "type": "boolean" }
                    }
                }
            },
            {
                "name": "aa_lang_doctor",
                "description": "Audit Rust/Go toolchains and detect RUSTC_WRAPPER conflicts.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": { "type": "string", "enum": ["rust", "go", "python", "typescript", "javascript", "cpp", "java", "kotlin", "csharp", "zig", "ruby", "php"] },
                        "cwd": { "type": "string" },
                        "strict": { "type": "boolean" }
                    }
                }
            },
            {
                "name": "aa_lang_init",
                "description": "Retrofit an existing Rust or Go repository with strict lints and CI configs.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": { "type": "string", "enum": ["rust", "go", "python", "typescript", "javascript", "cpp", "java", "kotlin", "csharp", "zig", "ruby", "php"] },
                        "cwd": { "type": "string" },
                        "dry_run": { "type": "boolean" }
                    }
                }
            },
            {
                "name": "aa_lang_audit",
                "description": "Run zero-compile static anti-pattern and wrapper conflict audit.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": { "type": "string", "enum": ["rust", "go", "python", "typescript", "javascript", "cpp", "java", "kotlin", "csharp", "zig", "ruby", "php"] },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_lang_rules",
                "description": "List all static anti-pattern audit rules across all 12 supported languages.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": { "type": "string", "enum": ["rust", "go", "python", "typescript", "javascript", "cpp", "java", "kotlin", "csharp", "zig", "ruby", "php"] }
                    }
                }
            },
            {
                "name": "aa_lang_fix",
                "description": "Preview or apply safe auto-formatting/auto-fixes for any supported language and re-audit.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": { "type": "string", "enum": ["rust", "go", "python", "typescript", "javascript", "cpp", "java", "kotlin", "csharp", "zig", "ruby", "php"] },
                        "cwd": { "type": "string" },
                        "apply": { "type": "boolean" }
                    }
                }
            },
            {
                "name": "aa_lang_deps",
                "description": "Audit lockfiles and dependencies for duplicate crates, openssl-sys, local Go replaces, or unpinned packages.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": { "type": "string", "enum": ["rust", "go", "python", "typescript", "javascript", "cpp", "java", "kotlin", "csharp", "zig", "ruby", "php"] },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_lang_waive",
                "description": "Record a justified project-level audit rule waiver in .aa/waivers.json (rejects trivial reasons).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "rule": { "type": "string" },
                        "reason": { "type": "string" },
                        "file": { "type": "string" },
                        "cwd": { "type": "string" }
                    },
                    "required": ["rule", "reason"]
                }
            },
            {
                "name": "aa_lang_clean",
                "description": "Measure and reclaim ./target or Go build/test cache bloat.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": { "type": "string", "enum": ["rust", "go", "python", "typescript", "javascript", "cpp", "java", "kotlin", "csharp", "zig", "ruby", "php"] },
                        "cwd": { "type": "string" },
                        "dry_run": { "type": "boolean" }
                    }
                }
            },
            {
                "name": "aa_lang_gate",
                "description": "Run full non-skippable verification gate (audit, fmt, lint, test, advisories).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": { "type": "string", "enum": ["rust", "go", "python", "typescript", "javascript", "cpp", "java", "kotlin", "csharp", "zig", "ruby", "php"] },
                        "cwd": { "type": "string" },
                        "strict": { "type": "boolean" }
                    }
                }
            },
            {
                "name": "aa_port_langs",
                "description": "List all 22+ built-in porting languages and detect installed host runtimes.",
                "inputSchema": {
                    "type": "object",
                    "properties": {}
                }
            },
            {
                "name": "aa_port_analyze",
                "description": "Analyze source files in any supported language to rank differential porting candidates.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "from": { "type": "string" }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "aa_port_bridge",
                "description": "Scaffold a JSON-over-stdio differential porting bridge from any language to any language.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "unit": { "type": "string" },
                        "from": { "type": "string" },
                        "to": { "type": "string" },
                        "source_cmd": { "type": "string" },
                        "target_cmd": { "type": "string" },
                        "cwd": { "type": "string" }
                    },
                    "required": ["unit", "to"]
                }
            },
            {
                "name": "aa_port_diff",
                "description": "Replay recorded cases against target port and report exact JSON-path mismatches.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "unit": { "type": "string" },
                        "cwd": { "type": "string" }
                    },
                    "required": ["unit"]
                }
            },
            {
                "name": "aa_port_gate",
                "description": "Run differential porting gate (known-diffs lock, recorded replay, perturbed fuzzing).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "unit": { "type": "string" },
                        "cwd": { "type": "string" },
                        "fuzz": { "type": "integer" }
                    },
                    "required": ["unit"]
                }
            },
            {
                "name": "aa_re_inspect",
                "description": "Read-only static inspection of ELF/PE/Mach-O, ASAR, APK/ZIP, JS/TS, or HAR targets.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string" }
                    },
                    "required": ["target"]
                }
            },
            {
                "name": "aa_re_asar",
                "description": "Inspect Electron .asar archive and trace IPC channels.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "archive": { "type": "string" },
                        "trace_ipc": { "type": "boolean" }
                    },
                    "required": ["archive"]
                }
            },
            {
                "name": "aa_re_expose_gate",
                "description": "CI security gate checking builds for leaked .map source maps, secrets, and IPC surface.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "aa_game_verify",
                "description": "Verify playable browser game static contract and headless Chromium CDP invariants.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "dir": { "type": "string" },
                        "strict": { "type": "boolean" }
                    },
                    "required": ["dir"]
                }
            },
            {
                "name": "aa_video_verify",
                "description": "Verify programmatic video composition.json, window.__AA_VIDEO__ seek contract, and Chromium/ffmpeg readiness.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "dir": { "type": "string" },
                        "strict": { "type": "boolean" }
                    },
                    "required": ["dir"]
                }
            },
            {
                "name": "aa_web_audit",
                "description": "Run zero-runtime WCAG 2.2 accessibility and anti-slop UI/UX design audit on HTML/CSS/TSX/Vue/Svelte.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "strict": { "type": "boolean" }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "aa_web_tokens",
                "description": "Extract CSS custom property design tokens and verify WCAG 2.2 AA (>=4.5:1) contrast ratios.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "aa_web_new",
                "description": "Scaffold an intentional, WCAG AA compliant, anti-slop web project with DESIGN.md and tokens.css.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "template": { "type": "string", "enum": ["landing", "dashboard", "docs", "app"] },
                        "palette": { "type": "string", "enum": ["editorial", "obsidian", "brutalist", "warm"] },
                        "cwd": { "type": "string" }
                    },
                    "required": ["name"]
                }
            },
            {
                "name": "aa_setup",
                "description": "Detect coding agents and preview or install MCP config and skills.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "agent": { "type": "string", "enum": ["all", "claude", "codex", "cursor", "gemini", "opencode", "pi"] },
                        "dry_run": { "type": "boolean" }
                    }
                }
            },
            {
                "name": "aa_re_strings",
                "description": "Extract printable ASCII strings with exact hex file offsets from any binary (read-only).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string" },
                        "min_len": { "type": "integer" },
                        "filter": { "type": "string" }
                    },
                    "required": ["target"]
                }
            },
            {
                "name": "aa_inspect_diff",
                "description": "Diff two saved EvidenceReceipt JSON files and exit 2 on any check regression.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "base": { "type": "string" },
                        "head": { "type": "string" }
                    },
                    "required": ["base", "head"]
                }
            },
            {
                "name": "aa_fast_scan",
                "description": "Profile a slow command baseline and statically scan workspace for hot-path performance anti-patterns.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "cmd": { "type": "string" },
                        "runs": { "type": "integer" },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_fast_verify",
                "description": "Run interleaved A/B benchmark with BLAKE3 output parity and noise-gated WIN/INCONCLUSIVE/REGRESSION verdict.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "baseline": { "type": "string" },
                        "candidate": { "type": "string" },
                        "runs": { "type": "integer" },
                        "cwd": { "type": "string" }
                    },
                    "required": ["baseline", "candidate"]
                }
            },
            {
                "name": "aa_fast_plan",
                "description": "Compare native in-language optimization vs porting hot paths with available host compilers.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "mode": { "type": "string", "enum": ["auto", "native", "port"] },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_sec_scan",
                "description": "Scan workspace for hardcoded secrets, tokens, private keys, and database credentials.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_sec_sbom",
                "description": "Generate a pure-Rust CycloneDX 1.5 JSON SBOM from Cargo.lock, go.mod, package.json, and requirements.txt.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "out": { "type": "string" },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_sec_license",
                "description": "Verify repository LICENSE file and SPDX license allowlist compliance.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "allow": { "type": "string" },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_report",
                "description": "Generate a unified multi-engine Engineering Health Report in self-contained HTML or Markdown.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["html", "md"] },
                        "out": { "type": "string" },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_hooks_status",
                "description": "Inspect installed local git hooks and whether they are managed by aa.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_arch_graph",
                "description": "Extract dependency graph, detect circular dependencies, and emit a Mermaid diagram.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "out": { "type": "string" },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_arch_complexity",
                "description": "Enforce polyglot file LOC and brace-nesting complexity ceilings.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "max_loc": { "type": "integer" },
                        "max_depth": { "type": "integer" },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_arch_boundaries",
                "description": "Enforce architectural layer boundaries defined in .aa/arch.toml.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "config": { "type": "string" },
                        "cwd": { "type": "string" }
                    }
                }
            },
            {
                "name": "aa_selftest",
                "description": "Run fault-injected selftest proving aa gates catch deliberate defects.",
                "inputSchema": {
                    "type": "object",
                    "properties": {}
                }
            }
        ]
    })
}

/// Handle a single JSON-RPC 2.0 request line, returning `None` for notifications.
pub fn handle_line<F>(line: &str, dispatch: &F) -> Option<String>
where
    F: Fn(&str, &Value) -> Result<EvidenceReceipt, String>,
{
    let req: RpcRequest = match serde_json::from_str(line) {
        Ok(parsed) => parsed,
        Err(err) => {
            let resp = RpcResponse {
                jsonrpc: "2.0",
                id: Value::Null,
                result: None,
                error: Some(RpcError {
                    code: -32700,
                    message: format!("parse error: {err}"),
                }),
            };
            return serde_json::to_string(&resp).ok();
        }
    };

    let id = req.id?;

    let resp = match req.method.as_str() {
        "initialize" => RpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "absolutely-anything",
                    "version": env!("CARGO_PKG_VERSION")
                }
            })),
            error: None,
        },
        "ping" => RpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({})),
            error: None,
        },
        "tools/list" => RpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(tool_definitions()),
            error: None,
        },
        "tools/call" => {
            let name = req
                .params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let args = req
                .params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            match dispatch(name, &args) {
                Ok(receipt) => {
                    let is_error = receipt.exit_code != 0;
                    let text = receipt
                        .to_json_pretty()
                        .unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}"));
                    RpcResponse {
                        jsonrpc: "2.0",
                        id,
                        result: Some(json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": is_error
                        })),
                        error: None,
                    }
                }
                Err(msg) => RpcResponse {
                    jsonrpc: "2.0",
                    id,
                    result: None,
                    error: Some(RpcError {
                        code: -32602,
                        message: msg,
                    }),
                },
            }
        }
        other => RpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(RpcError {
                code: -32601,
                message: format!("method not found: {other}"),
            }),
        },
    };

    serde_json::to_string(&resp).ok()
}

/// Run the stdio JSON-RPC 2.0 MCP loop until EOF.
pub fn run_stdio_server<R, W, F>(mut reader: R, mut writer: W, dispatch: F) -> std::io::Result<()>
where
    R: BufRead,
    W: Write,
    F: Fn(&str, &Value) -> Result<EvidenceReceipt, String>,
{
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(reply) = handle_line(trimmed, &dispatch) {
            writeln!(writer, "{reply}")?;
            writer.flush()?;
        }
    }
    Ok(())
}

type SharedDispatch = Arc<dyn Fn(&str, &Value) -> Result<EvidenceReceipt, String> + Send + Sync>;

async fn http_mcp_handler(State(dispatch): State<SharedDispatch>, body: String) -> Response {
    match handle_line(&body, &|name, args| dispatch(name, args)) {
        Some(reply) => {
            let mut resp = (StatusCode::OK, reply).into_response();
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            resp
        }
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// Run the Streamable HTTP JSON-RPC 2.0 MCP endpoint on `127.0.0.1:<port>/mcp`.
pub async fn run_http_server<F>(port: u16, dispatch: F) -> Result<(), String>
where
    F: Fn(&str, &Value) -> Result<EvidenceReceipt, String> + Send + Sync + 'static,
{
    let shared: SharedDispatch = Arc::new(dispatch);
    let app = Router::new()
        .route("/mcp", post(http_mcp_handler))
        .with_state(shared);
    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("bind {addr}: {e}"))?;
    axum::serve(listener, app)
        .await
        .map_err(|e| format!("mcp http serve error: {e}"))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use aa_core::{CheckResult, Strictness};

    use super::*;

    #[test]
    fn handles_initialize_and_tools_list() {
        let dispatch = |_name: &str, _args: &Value| {
            Ok(EvidenceReceipt::finalize(
                "aa.test",
                Instant::now(),
                None,
                vec![CheckResult::pass("ok")],
                Vec::new(),
                Vec::new(),
                Strictness::Normal,
            ))
        };

        let init_req = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        let init_reply = handle_line(init_req, &dispatch).unwrap();
        let init_val: Value = serde_json::from_str(&init_reply).unwrap();
        assert_eq!(
            init_val["result"]["serverInfo"]["name"],
            "absolutely-anything"
        );

        let list_req = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#;
        let list_reply = handle_line(list_req, &dispatch).unwrap();
        let list_val: Value = serde_json::from_str(&list_reply).unwrap();
        assert!(list_val["result"]["tools"].as_array().unwrap().len() >= 14);

        let notif = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert!(handle_line(notif, &dispatch).is_none());
    }
}
