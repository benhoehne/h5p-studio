mod ajax;
mod ajax_post;
mod render;

use crate::error::Result;
use crate::libraries::LibraryStore;
use crate::session::WorkspaceManager;
use crate::types::{LibraryId, LibrarySet};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::Router;
use serde::Deserialize;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tower::ServiceExt;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::{DefaultMakeSpan, DefaultOnRequest, DefaultOnResponse, TraceLayer};
use tracing::Level;

const CLIENT_LOG_MAX_BYTES: usize = 8 * 1024;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClientLogPayload {
    source: String,
    message: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    line: Option<u32>,
}

#[derive(Clone)]
pub struct AppState {
    pub workspace: Arc<WorkspaceManager>,
    pub url_prefix: String,
}

impl AppState {
    pub fn prefixed(&self, path: &str) -> String {
        format!("{}{path}", self.url_prefix)
    }
}

pub struct ServerHandle {
    pub addr: SocketAddr,
    pub secret: String,
    pub base_url: String,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl ServerHandle {
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn url_prefix(&self) -> String {
        format!("/{}", self.secret)
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

pub fn generate_server_secret() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub fn build_router(
    workspace: Arc<WorkspaceManager>,
    secret: impl Into<String>,
    expected_host: impl Into<String>,
) -> Router {
    let core_dir = workspace.assets.core_dir.clone();
    let editor_dir = workspace.assets.editor_dir.clone();
    let mathjax_dir = workspace.assets.mathjax_dir.clone();
    let secret = secret.into();
    let url_prefix = format!("/{secret}");
    let expected_host = Arc::new(expected_host.into());
    let state = AppState {
        workspace,
        url_prefix: url_prefix.clone(),
    };

    let trace = TraceLayer::new_for_http()
        .make_span_with(DefaultMakeSpan::new().level(Level::DEBUG))
        .on_request(DefaultOnRequest::new().level(Level::DEBUG))
        .on_response(DefaultOnResponse::new().level(Level::DEBUG));

    let inner = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/view/player/{session_id}", get(render::render_player))
        .route("/view/editor/{session_id}", get(render::render_editor))
        .route(
            "/h5p/ajax/{session_id}",
            get(ajax::handle_get_ajax).post(ajax::handle_post_ajax),
        )
        .route(
            "/h5p/client-log/{session_id}",
            post(handle_client_log).layer(DefaultBodyLimit::max(CLIENT_LOG_MAX_BYTES)),
        )
        .route(
            "/h5p/content-user-data/{session_id}/{content_id}/{data_type}/{sub_content_id}",
            get(ajax::get_user_data).post(ajax::set_user_data),
        )
        .route(
            "/h5p/content-user-data/{session_id}",
            delete(ajax::reset_user_data),
        )
        .route("/h5p/libraries/{first}/{*rest}", get(serve_library_file))
        .route(
            "/h5p/content/{session_id}/{*file_path}",
            get(serve_content_file),
        )
        .route("/h5p/tmp/{session_id}/{*file_path}", get(serve_tmp_file))
        .nest_service("/h5p/core", ServeDir::new(core_dir))
        .nest_service("/h5p/editor", ServeDir::new(editor_dir));
    // Local MathJax 2 for legacy H5P.MathDisplay; without the folder the route stays 404.
    // ServeDir rejects `..` and absolute path segments, so it cannot leave the directory.
    let inner = match mathjax_dir {
        Some(dir) => inner.nest_service("/h5p/mathjax", ServeDir::new(dir)),
        None => inner,
    };
    let inner = inner
        .layer(middleware::from_fn(cache_immutable_h5p_assets))
        .with_state(state);

    Router::new()
        .nest(&url_prefix, inner)
        .layer(DefaultBodyLimit::max(512 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(expected_host, check_host))
        .layer(middleware::from_fn(log_error_responses))
        .layer(trace)
}

async fn cache_immutable_h5p_assets(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let is_immutable_static = path.contains("/h5p/core/")
        || path.contains("/h5p/editor/")
        || path.contains("/h5p/mathjax/");
    let mut res = next.run(req).await;
    if is_immutable_static && res.status().is_success() {
        res.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=86400, immutable"),
        );
    }
    res
}

async fn check_host(
    State(expected_host): State<Arc<String>>,
    req: Request,
    next: Next,
) -> Response {
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|h| h == expected_host.as_str());
    if !host_ok {
        return StatusCode::NOT_FOUND.into_response();
    }
    next.run(req).await
}

async fn log_error_responses(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let res = next.run(req).await;
    let status = res.status();
    if status.as_u16() >= 400 {
        tracing::warn!(
            method = %method,
            path = %path,
            status = status.as_u16(),
            "HTTP error response"
        );
    }
    res
}

async fn handle_client_log(AxumPath(session_id): AxumPath<String>, req: Request) -> Response {
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), CLIENT_LOG_MAX_BYTES).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let Ok(payload) = serde_json::from_slice::<ClientLogPayload>(&bytes) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !matches!(payload.source.as_str(), "player" | "editor") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    tracing::warn!(
        session_id = %session_id,
        source = %payload.source,
        url = payload.url.as_deref().unwrap_or(""),
        line = payload.line.unwrap_or(0),
        "Client JS error: {}",
        payload.message
    );
    StatusCode::NO_CONTENT.into_response()
}

pub async fn start_server(workspace: Arc<WorkspaceManager>) -> Result<ServerHandle> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let secret = generate_server_secret();
    let expected_host = format!("127.0.0.1:{}", addr.port());
    let router = build_router(workspace, secret.clone(), expected_host);
    let base_url = format!("http://127.0.0.1:{}/{secret}", addr.port());
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();

    tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await;
    });

    Ok(ServerHandle {
        addr,
        secret,
        base_url,
        shutdown_tx: Some(tx),
    })
}

async fn serve_library_file(
    State(state): State<AppState>,
    AxumPath((first, rest)): AxumPath<(String, String)>,
    req: Request,
) -> Response {
    if uuid::Uuid::parse_str(&first).is_ok() {
        let Some((lib_dir, file_path)) = rest.split_once('/') else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let Ok(session_arc) = state.workspace.get_session(&first) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let Some(lib_id) = LibraryId::parse(lib_dir) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let resolved_path = {
            let s = session_arc.read();
            LibraryStore::resolve(&s.library_view, &lib_id)
                .and_then(|lib| lib.safe_file_path(file_path).ok())
        };
        return serve_file_with_ranges(resolved_path, req, true).await;
    }

    let Some(lib_id) = LibraryId::parse(&first) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let view = state.workspace.libraries().prepared_view(LibrarySet::V128);
    let resolved_path =
        LibraryStore::resolve(&view, &lib_id).and_then(|lib| lib.safe_file_path(&rest).ok());
    serve_file_with_ranges(resolved_path, req, true).await
}

async fn serve_content_file(
    State(state): State<AppState>,
    AxumPath((session_id, file_path)): AxumPath<(String, String)>,
    req: Request,
) -> Response {
    let Ok(session_arc) = state.workspace.get_session(&session_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let clean = file_path.trim_start_matches('/');
    if clean.contains("..") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let resolved = {
        let s = session_arc.read();
        let primary = s.content_dir().join(clean);
        if primary.is_file() {
            Some(primary)
        } else {
            let fallback = s.tmp_dir().join(clean);
            fallback.is_file().then_some(fallback)
        }
    };
    serve_file_with_ranges(resolved, req, false).await
}

async fn serve_tmp_file(
    State(state): State<AppState>,
    AxumPath((session_id, file_path)): AxumPath<(String, String)>,
    req: Request,
) -> Response {
    let Ok(session_arc) = state.workspace.get_session(&session_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let clean = file_path.trim_start_matches('/');
    if clean.contains("..") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let resolved = {
        let s = session_arc.read();
        let candidate = s.tmp_dir().join(clean);
        if candidate.is_file() {
            Some(candidate)
        } else {
            let fallback = s.content_dir().join(clean);
            fallback.is_file().then_some(fallback)
        }
    };
    serve_file_with_ranges(resolved, req, false).await
}

async fn serve_file_with_ranges(path: Option<PathBuf>, req: Request, immutable: bool) -> Response {
    let Some(path) = path else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let cache_hdr = if immutable {
        HeaderValue::from_static("public, max-age=86400, immutable")
    } else {
        HeaderValue::from_static("no-cache")
    };
    match ServeFile::new(path).oneshot(req).await {
        Ok(mut res) => {
            res.headers_mut().insert(header::CACHE_CONTROL, cache_hdr);
            res.map(Body::new)
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
