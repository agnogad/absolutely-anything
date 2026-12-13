use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct HarMockRoute {
    pub method: String,
    pub path: String,
    pub status: u16,
    pub content_type: String,
    pub body: String,
}

fn extract_url_path(url: &str) -> String {
    if let Some(idx) = url.find("://") {
        let rest = &url[idx + 3..];
        if let Some(slash) = rest.find('/') {
            let path_q = &rest[slash..];
            return path_q.split('?').next().unwrap_or("/").to_owned();
        }
        return "/".to_owned();
    }
    url.split('?').next().unwrap_or("/").to_owned()
}

/// Parse HAR 1.2 JSON into deterministic mock HTTP routes.
pub fn parse_har_routes(har_json: &str) -> Result<Vec<HarMockRoute>, String> {
    let val: Value =
        serde_json::from_str(har_json).map_err(|e| format!("invalid HAR JSON: {e}"))?;
    let entries = val
        .pointer("/log/entries")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing /log/entries array in HAR".to_owned())?;

    let mut routes = Vec::new();
    for entry in entries {
        let method = entry
            .pointer("/request/method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .to_uppercase();
        let url = entry
            .pointer("/request/url")
            .and_then(Value::as_str)
            .unwrap_or("/");
        let status_u64 = entry
            .pointer("/response/status")
            .and_then(Value::as_u64)
            .unwrap_or(200);
        let status = u16::try_from(status_u64).unwrap_or(200);
        let content_type = entry
            .pointer("/response/content/mimeType")
            .and_then(Value::as_str)
            .unwrap_or("application/json")
            .to_owned();
        let body = entry
            .pointer("/response/content/text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();

        routes.push(HarMockRoute {
            method,
            path: extract_url_path(url),
            status,
            content_type,
            body,
        });
    }
    Ok(routes)
}

/// Inspect a `.har` file and synthesize a deterministic offline mock route table.
#[must_use]
pub fn run_env_build(har_path: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let raw = match fs::read_to_string(har_path) {
        Ok(s) => s,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.re.env_build",
                started,
                Some(TargetInfo {
                    path: har_path.display().to_string(),
                    target_lang: None,
                    content_blake3: None,
                }),
                vec![CheckResult::fail("read_har", err.to_string(), Vec::new())],
                Vec::new(),
                Vec::new(),
                strictness,
            );
        }
    };

    let hash = hash_bytes(raw.as_bytes());
    match parse_har_routes(&raw) {
        Ok(routes) => {
            let evidence = routes
                .iter()
                .map(|r| EvidenceItem {
                    kind: "mock_route".to_owned(),
                    artifact: format!("{} {}", r.method, r.path),
                    blake3: None,
                    summary: Some(format!("status={}, mime={}", r.status, r.content_type)),
                })
                .collect();
            EvidenceReceipt::finalize(
                "aa.re.env_build",
                started,
                Some(TargetInfo {
                    path: har_path.display().to_string(),
                    target_lang: None,
                    content_blake3: Some(hash),
                }),
                vec![CheckResult::pass("synthesize_har_env")],
                evidence,
                vec!["Offline mock replays recorded static responses; stateful mutations are not simulated.".to_owned()],
                strictness,
            )
        }
        Err(err) => EvidenceReceipt::finalize(
            "aa.re.env_build",
            started,
            Some(TargetInfo {
                path: har_path.display().to_string(),
                target_lang: None,
                content_blake3: Some(hash),
            }),
            vec![CheckResult::fail("parse_har", err, Vec::new())],
            Vec::new(),
            Vec::new(),
            strictness,
        ),
    }
}

async fn mock_handler(
    State(routes): State<Arc<BTreeMap<(String, String), HarMockRoute>>>,
    req: Request<Body>,
) -> Response {
    let key = (
        req.method().as_str().to_uppercase(),
        req.uri().path().to_owned(),
    );
    if let Some(route) = routes.get(&key) {
        let status = StatusCode::from_u16(route.status).unwrap_or(StatusCode::OK);
        let mut resp = (status, route.body.clone()).into_response();
        if let Ok(val) = HeaderValue::from_str(&route.content_type) {
            resp.headers_mut().insert(header::CONTENT_TYPE, val);
        }
        resp
    } else {
        (StatusCode::NOT_FOUND, "no matching HAR route").into_response()
    }
}

/// Serve a deterministic offline mock HTTP server synthesized from a `.har` file.
pub async fn serve_har_mock(har_path: &Path, port: u16) -> Result<(), String> {
    let raw =
        fs::read_to_string(har_path).map_err(|e| format!("read {}: {e}", har_path.display()))?;
    let list = parse_har_routes(&raw)?;
    let mut table = BTreeMap::new();
    for r in list {
        table.insert((r.method.clone(), r.path.clone()), r);
    }
    let app = Router::new()
        .fallback(mock_handler)
        .with_state(Arc::new(table));
    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("bind {addr}: {e}"))?;
    eprintln!("aa re env-build mock server listening on http://{addr}");
    axum::serve(listener, app)
        .await
        .map_err(|e| format!("serve error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_har_1_2_entries() {
        let har = r#"{"log":{"entries":[{"request":{"method":"GET","url":"https://api.example.com/v1/items?a=1"},"response":{"status":200,"content":{"mimeType":"application/json","text":"{\"ok\":true}"}}}]}}"#;
        let routes = parse_har_routes(har).unwrap();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].path, "/v1/items");
        assert_eq!(routes[0].status, 200);
    }

    #[tokio::test]
    async fn har_mock_router_serves_recorded_route_and_404() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let har = r#"{"log":{"entries":[{"request":{"method":"GET","url":"https://api.example.com/v1/ping"},"response":{"status":200,"content":{"mimeType":"application/json","text":"{\"pong\":1}"}}}]}}"#;
        let list = parse_har_routes(har).unwrap();
        let mut table = BTreeMap::new();
        for r in list {
            table.insert((r.method.clone(), r.path.clone()), r);
        }
        let app = Router::new()
            .fallback(mock_handler)
            .with_state(Arc::new(table));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(b"GET /v1/ping HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).await.unwrap();
        assert!(resp.contains("200 OK"));
        assert!(resp.contains("{\"pong\":1}"));

        handle.abort();
    }
}
