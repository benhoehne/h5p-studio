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
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::Router;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tower::ServiceExt;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
pub struct AppState {
    pub workspace: Arc<WorkspaceManager>,
}

pub struct ServerHandle {
    pub addr: SocketAddr,
    pub base_url: String,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl ServerHandle {
    pub fn port(&self) -> u16 {
        self.addr.port()
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

pub fn build_router(workspace: Arc<WorkspaceManager>) -> Router {
    let core_dir = workspace.assets.core_dir.clone();
    let editor_dir = workspace.assets.editor_dir.clone();
    let state = AppState { workspace };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/view/player/{session_id}", get(render::render_player))
        .route("/view/editor/{session_id}", get(render::render_editor))
        .route(
            "/h5p/ajax/{session_id}",
            get(ajax::handle_get_ajax).post(ajax::handle_post_ajax),
        )
        .route(
            "/h5p/content-user-data/{session_id}/{content_id}/{data_type}/{sub_content_id}",
            get(ajax::get_user_data).post(ajax::set_user_data),
        )
        .route(
            "/h5p/content-user-data/{session_id}",
            delete(ajax::reset_user_data),
        )
        .route(
            "/h5p/libraries/{first}/{*rest}",
            get(serve_library_file),
        )
        .route(
            "/h5p/content/{session_id}/{*file_path}",
            get(serve_content_file),
        )
        .route("/h5p/tmp/{session_id}/{*file_path}", get(serve_tmp_file))
        .nest_service("/h5p/core", ServeDir::new(core_dir))
        .nest_service("/h5p/editor", ServeDir::new(editor_dir))
        .layer(DefaultBodyLimit::max(512 * 1024 * 1024))
        .layer(cors)
        .with_state(state)
}

pub async fn start_server(workspace: Arc<WorkspaceManager>) -> Result<ServerHandle> {
    let router = build_router(workspace);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let base_url = format!("http://127.0.0.1:{}", addr.port());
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
            let view = state
                .workspace
                .libraries
                .merged_view(s.library_set, Some(&s.embedded_libraries));
            LibraryStore::resolve(&view, &lib_id)
                .and_then(|lib| lib.safe_file_path(file_path).ok())
        };
        return serve_file_with_ranges(resolved_path, req).await;
    }

    let Some(lib_id) = LibraryId::parse(&first) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let view = state.workspace.libraries.merged_view(LibrarySet::V128, None);
    let resolved_path = LibraryStore::resolve(&view, &lib_id)
        .and_then(|lib| lib.safe_file_path(&rest).ok());
    serve_file_with_ranges(resolved_path, req).await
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
    serve_file_with_ranges(resolved, req).await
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
    serve_file_with_ranges(resolved, req).await
}

async fn serve_file_with_ranges(path: Option<PathBuf>, req: Request) -> Response {
    let Some(path) = path else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match ServeFile::new(path).oneshot(req).await {
        Ok(mut res) => {
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-cache"),
            );
            res.map(Body::new)
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
