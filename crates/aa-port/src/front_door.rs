use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::ShadowMode;

#[derive(Debug, Clone, Deserialize)]
pub struct RoutesConfig {
    #[serde(default)]
    pub ported_prefixes: Vec<String>,
}

#[derive(Debug, Clone)]
struct ProxyState {
    upstream: String,
    port_target: String,
    ported_prefixes: Vec<String>,
    shadow: ShadowMode,
    client: reqwest::Client,
}

pub fn load_routes_config(path: &Path) -> Result<RoutesConfig, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    toml::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))
}

fn should_route_to_port(path: &str, prefixes: &[String]) -> bool {
    prefixes.iter().any(|p| path.starts_with(p))
}

async fn forward_request(
    client: &reqwest::Client,
    base_url: &str,
    method: reqwest::Method,
    path_and_query: &str,
    headers: &BTreeMap<String, String>,
    body_bytes: Vec<u8>,
) -> Result<(StatusCode, Vec<u8>), String> {
    let url = format!("{}{}", base_url.trim_end_matches('/'), path_and_query);
    let mut req = client.request(method, &url).body(body_bytes);
    for (k, v) in headers {
        if !k.eq_ignore_ascii_case("host") {
            req = req.header(k, v);
        }
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    Ok((status, bytes.to_vec()))
}

async fn proxy_handler(State(state): State<Arc<ProxyState>>, req: Request<Body>) -> Response {
    let method = reqwest::Method::from_bytes(req.method().as_str().as_bytes())
        .unwrap_or(reqwest::Method::GET);
    let path_and_query = req
        .uri()
        .path_and_query()
        .map_or("/", axum::http::uri::PathAndQuery::as_str)
        .to_owned();
    let mut hdrs = BTreeMap::new();
    for (k, v) in req.headers() {
        if let Ok(val) = v.to_str() {
            hdrs.insert(k.as_str().to_owned(), val.to_owned());
        }
    }
    let body_bytes = match axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024).await {
        Ok(b) => b.to_vec(),
        Err(_) => return (StatusCode::PAYLOAD_TOO_LARGE, "body exceeds 4 MiB").into_response(),
    };

    let to_port = should_route_to_port(&path_and_query, &state.ported_prefixes);
    let primary_base = if to_port {
        &state.port_target
    } else {
        &state.upstream
    };

    if to_port && state.shadow == ShadowMode::Enabled {
        let shadow_state = Arc::clone(&state);
        let shadow_method = method.clone();
        let shadow_pq = path_and_query.clone();
        let shadow_hdrs = hdrs.clone();
        let shadow_body = body_bytes.clone();
        tokio::spawn(async move {
            let _ = forward_request(
                &shadow_state.client,
                &shadow_state.upstream,
                shadow_method,
                &shadow_pq,
                &shadow_hdrs,
                shadow_body,
            )
            .await;
        });
    }

    match forward_request(
        &state.client,
        primary_base,
        method,
        &path_and_query,
        &hdrs,
        body_bytes,
    )
    .await
    {
        Ok((status, bytes)) => (status, bytes).into_response(),
        Err(err) => (StatusCode::BAD_GATEWAY, format!("proxy error: {err}")).into_response(),
    }
}

/// Start the pure-Rust `axum` strangler-fig proxy on `listen_addr`.
pub async fn serve_front_door(
    listen_addr: &str,
    upstream: String,
    port_target: String,
    routes: RoutesConfig,
    shadow: ShadowMode,
) -> Result<(), String> {
    let state = Arc::new(ProxyState {
        upstream,
        port_target,
        ported_prefixes: routes.ported_prefixes,
        shadow,
        client: reqwest::Client::new(),
    });
    let app = Router::new().fallback(proxy_handler).with_state(state);
    let listener = tokio::net::TcpListener::bind(listen_addr)
        .await
        .map_err(|e| format!("bind {listen_addr}: {e}"))?;
    eprintln!("aa port front-door listening on http://{listen_addr}");
    axum::serve(listener, app)
        .await
        .map_err(|e| format!("serve error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_matching_prefixes_to_port() {
        let prefixes = vec!["/api/v2/pricing".to_owned()];
        assert!(should_route_to_port("/api/v2/pricing/quote", &prefixes));
        assert!(!should_route_to_port("/api/v1/legacy", &prefixes));
    }

    #[tokio::test]
    async fn live_front_door_routes_migrated_and_legacy_traffic() {
        use axum::routing::get;

        let upstream_app = Router::new().route("/legacy", get(|| async { "from-upstream" }));
        let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_addr = upstream_listener.local_addr().unwrap();
        let h1 = tokio::spawn(async move {
            let _ = axum::serve(upstream_listener, upstream_app).await;
        });

        let port_app = Router::new().route("/ported/calc", get(|| async { "from-port" }));
        let port_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port_addr = port_listener.local_addr().unwrap();
        let h2 = tokio::spawn(async move {
            let _ = axum::serve(port_listener, port_app).await;
        });

        let state = Arc::new(ProxyState {
            upstream: format!("http://{upstream_addr}"),
            port_target: format!("http://{port_addr}"),
            ported_prefixes: vec!["/ported".to_owned()],
            shadow: ShadowMode::Disabled,
            client: reqwest::Client::new(),
        });
        let proxy_app = Router::new().fallback(proxy_handler).with_state(state);
        let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let h3 = tokio::spawn(async move {
            let _ = axum::serve(proxy_listener, proxy_app).await;
        });

        let client = reqwest::Client::new();
        let r_legacy = client
            .get(format!("http://{proxy_addr}/legacy"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let r_port = client
            .get(format!("http://{proxy_addr}/ported/calc"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();

        assert_eq!(r_legacy, "from-upstream");
        assert_eq!(r_port, "from-port");

        h1.abort();
        h2.abort();
        h3.abort();
    }
}
