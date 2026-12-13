use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use tokio::task::JoinHandle;

fn content_type_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

async fn static_handler(State(root): State<Arc<PathBuf>>, uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let rel = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };
    if rel.contains("..") {
        return (StatusCode::BAD_REQUEST, "invalid path").into_response();
    }
    let full = root.join(rel);
    match fs::read(&full) {
        Ok(bytes) => {
            let mut resp = (StatusCode::OK, bytes).into_response();
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(content_type_for(&full)),
            );
            resp
        }
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

fn build_router(dir: &Path) -> Router {
    Router::new()
        .fallback(static_handler)
        .with_state(Arc::new(dir.to_path_buf()))
}

/// Serve a game directory on `127.0.0.1:<port>`.
pub async fn serve_game(dir: &Path, port: u16) -> Result<(), String> {
    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("bind {addr}: {e}"))?;
    eprintln!("aa game serve listening on http://{addr}");
    axum::serve(listener, build_router(dir))
        .await
        .map_err(|e| format!("serve error: {e}"))
}

/// Spawn an ephemeral in-process game server on `127.0.0.1:0` for automated CDP verification.
pub async fn spawn_ephemeral_server(dir: &Path) -> Result<(SocketAddr, JoinHandle<()>), String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind ephemeral port: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr: {e}"))?;
    let router = build_router(dir);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok((addr, handle))
}
