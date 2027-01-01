use crate::error::{H5pError, Result};
use crate::install::{InstallOutcome, OpenInstallRequest};
use crate::libraries::LibraryStore;
use crate::server::ajax::{build_content_type_cache_json, AjaxQuery};
use crate::server::AppState;
use crate::types::LibraryId;
use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, Path as AxumPath, Query, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use percent_encoding::percent_decode_str;
use serde_json::{json, Map, Value};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempPath;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub async fn handle_post_ajax(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
    Query(q): Query<AjaxQuery>,
    req: Request,
) -> Response {
    let Ok(session_arc) = state.workspace.get_session(&session_id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "Session not found"})),
        )
            .into_response();
    };
    // One spelling for each document: an id can also be written in capitals or without hyphens.
    let session_id = session_arc.read().id.to_string();
    let action = q.action.as_deref().unwrap_or("");
    let view = Arc::clone(&session_arc.read().library_view);

    match action {
        "files" => handle_file_upload(&session_arc, req).await,
        "libraries" => {
            let libs = extract_library_list(req).await;
            let mut out = Vec::new();
            for uber in libs {
                if let Some(id) = LibraryId::parse(&uber) {
                    if let Some(lib) = LibraryStore::resolve(&view, &id) {
                        out.push(json!({
                            "uberName": lib.id.ubername(),
                            "name": lib.id.machine_name,
                            "majorVersion": lib.id.major_version,
                            "minorVersion": lib.id.minor_version,
                            "title": lib.meta.title,
                            "runnable": lib.meta.runnable,
                            // An installed library can be used, whatever the hub says.
                            "restricted": false,
                            "tutorialUrl": "",
                            "metadataSettings": lib.meta.metadata_settings
                        }));
                    }
                }
            }
            Json(Value::Array(out)).into_response()
        }
        "translations" => {
            let lang = q.language.unwrap_or_else(|| "en".to_string());
            let libs = extract_library_list(req).await;
            let res = tokio::task::spawn_blocking(move || {
                let mut data = Map::new();
                for uber in libs {
                    if let Some(id) = LibraryId::parse(&uber) {
                        if let Some(lib) = LibraryStore::resolve(&view, &id) {
                            if let Some(raw) = lib.read_language_raw(&lang) {
                                data.insert(uber, Value::String(raw));
                            }
                        }
                    }
                }
                data
            })
            .await;
            match res {
                Ok(data) => Json(json!({ "success": true, "data": data })).into_response(),
                Err(e) => (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": e.to_string()})),
                )
                    .into_response(),
            }
        }
        "library-upload" => handle_library_upload(state, session_id, req).await,
        "library-install" => handle_library_install(state, session_id, q).await,
        "get-content" => (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "success": false,
                "message": "This action is not available offline. Use Upload to install a local .h5p package.",
                "errorCode": "OFFLINE_MODE"
            })),
        )
            .into_response(),
        "filter" => handle_filter(req).await,
        "set-finished" => Json(json!({ "success": true })).into_response(),
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("Unsupported POST action: {action}")})),
        )
            .into_response(),
    }
}

fn install_declined() -> Response {
    Json(json!({
        "success": false,
        "message": "Nothing was installed.",
        "errorCode": "INSTALL_DECLINED"
    }))
    .into_response()
}

fn install_pending() -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "success": false,
            "message": "Another installation waits for an answer.",
            "errorCode": "INSTALL_PENDING"
        })),
    )
        .into_response()
}

/// Runs an installation to its end even if the page gives up the request: the question stays on
/// the screen, and its answer counts.
async fn run_install<T: Send + 'static>(
    request: OpenInstallRequest,
    work: impl Future<Output = Result<T>> + Send + 'static,
) -> Result<T> {
    tokio::spawn(async move {
        let _request = request;
        work.await
    })
    .await
    .map_err(|e| H5pError::Io(std::io::Error::other(e)))?
}

async fn handle_library_install(state: AppState, session_id: String, q: AjaxQuery) -> Response {
    if state.workspace.hub_config().base_url.is_none() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "success": false,
                "message": "This action is not available offline. Configure a Content Type Hub in Settings or use Upload to install a local .h5p package.",
                "errorCode": "OFFLINE_MODE"
            })),
        )
            .into_response();
    }
    let Some(machine_name) = q.id.or(q.machine_name) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "success": false,
                "message": "Missing library machineName (`id`) parameter",
                "errorCode": "MISSING_LIBRARY_ID"
            })),
        )
            .into_response();
    };
    let Some(request) = state.workspace.begin_install_request(&session_id) else {
        return install_pending();
    };
    let (ws, id) = (Arc::clone(&state.workspace), session_id.clone());
    let work = async move { ws.install_library_from_hub(Some(&id), &machine_name).await };
    match run_install(request, work).await {
        Ok(InstallOutcome::Installed(_)) => {}
        Ok(InstallOutcome::Declined) => return install_declined(),
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "success": false,
                    "message": e.to_string(),
                    "errorCode": "HUB_INSTALL_FAILED"
                })),
            )
                .into_response();
        }
    }
    let Ok(session_arc) = state.workspace.get_session(&session_id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"success": false, "message": "Session not found"})),
        )
            .into_response();
    };
    let view = Arc::clone(&session_arc.read().library_view);
    let cache = build_content_type_cache_json(&state, &session_id, &view);
    Json(json!({ "success": true, "data": cache })).into_response()
}

async fn handle_filter(req: Request) -> Response {
    let is_multipart = req
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.starts_with("multipart/form-data"));

    let parsed = if is_multipart {
        let mut found = None;
        if let Ok(mut mp) = Multipart::from_request(req, &()).await {
            while let Ok(Some(field)) = mp.next_field().await {
                if field.name() == Some("libraryParameters") {
                    if let Ok(txt) = field.text().await {
                        found = serde_json::from_str::<Value>(&txt).ok();
                        break;
                    }
                }
            }
        }
        found.unwrap_or_else(|| json!({}))
    } else {
        let body_bytes = axum::body::to_bytes(req.into_body(), 32 * 1024 * 1024)
            .await
            .unwrap_or_default();
        let raw = String::from_utf8_lossy(&body_bytes);
        parse_form_pairs(&raw)
            .into_iter()
            .find(|(k, _)| k == "libraryParameters")
            .and_then(|(_, v)| serde_json::from_str::<Value>(&v).ok())
            .unwrap_or_else(|| json!({}))
    };

    Json(json!({ "success": true, "data": parsed })).into_response()
}

async fn handle_library_upload(state: AppState, session_id: String, req: Request) -> Response {
    let Ok(session_arc) = state.workspace.get_session(&session_id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"success": false, "message": "Session not found"})),
        )
            .into_response();
    };
    let Some(request) = state.workspace.begin_install_request(&session_id) else {
        return install_pending();
    };
    let Ok(mut multipart) = Multipart::from_request(req, &()).await else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"success": false, "message": "Invalid multipart upload"})),
        )
            .into_response();
    };

    let tmp_dir = session_arc.read().tmp_dir();
    if let Err(e) = tokio::fs::create_dir_all(&tmp_dir).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"success": false, "message": e.to_string()})),
        )
            .into_response();
    }

    // Deleted when dropped, also if the request is given up.
    let mut staged_h5p: Option<TempPath> = None;
    while let Ok(Some(mut field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "h5p" {
            let created = tempfile::Builder::new()
                .prefix(".h5p-upload-")
                .suffix(".h5p")
                .tempfile_in(&tmp_dir);
            let (mut file, part_path) = match created.map(|f| f.into_parts()) {
                Ok((file, path)) => (tokio::fs::File::from_std(file), path),
                Err(e) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({"success": false, "message": e.to_string()})),
                    )
                        .into_response();
                }
            };
            loop {
                match field.chunk().await {
                    Ok(Some(chunk)) => {
                        if let Err(e) = file.write_all(&chunk).await {
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                Json(json!({"success": false, "message": e.to_string()})),
                            )
                                .into_response();
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"success": false, "message": e.to_string()})),
                        )
                            .into_response();
                    }
                }
            }
            if let Err(e) = file.flush().await {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"success": false, "message": e.to_string()})),
                )
                    .into_response();
            }
            staged_h5p = Some(part_path);
        }
    }

    let Some(h5p_path) = staged_h5p else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"success": false, "message": "Missing h5p file field"})),
        )
            .into_response();
    };

    let (ws, id) = (Arc::clone(&state.workspace), session_id.clone());
    let work = async move { ws.install_uploaded_h5p(&id, &h5p_path).await };
    let package = match run_install(request, work).await {
        Ok(Some(package)) => package,
        Ok(None) => return install_declined(),
        Err(err) => {
            tracing::warn!(session_id = %session_id, error = %err, "Library upload rejected");
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "success": false, "message": err.to_string() })),
            )
                .into_response();
        }
    };
    tracing::info!(
        session_id = %session_id,
        installed_count = package.installed.len(),
        "Uploaded H5P package processed"
    );
    let view = Arc::clone(&session_arc.read().library_view);
    let content_types = build_content_type_cache_json(&state, &session_id, &view);
    Json(json!({
        "success": true,
        "data": {
            "h5p": package.h5p_json,
            "content": package.content_json,
            "contentTypes": content_types
        }
    }))
    .into_response()
}

async fn handle_file_upload(
    session_arc: &std::sync::Arc<parking_lot::RwLock<crate::session::DocumentSession>>,
    req: Request,
) -> Response {
    let Ok(mut multipart) = Multipart::from_request(req, &()).await else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "Invalid multipart upload"})),
        )
            .into_response();
    };

    let tmp_dir = session_arc.read().tmp_dir();
    if let Err(e) = tokio::fs::create_dir_all(&tmp_dir).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response();
    }

    let mut staged_path: Option<PathBuf> = None;
    let mut file_name = String::from("upload.bin");
    let mut content_type = String::from("application/octet-stream");
    let mut field_type = String::from("file");

    while let Ok(Some(mut field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            if let Some(fnm) = field.file_name() {
                file_name = fnm.to_string();
            }
            if let Some(ct) = field.content_type() {
                content_type = ct.to_string();
            }
            let part_path = tmp_dir.join(format!(".upload-{}.part", Uuid::new_v4().simple()));
            let mut file = match tokio::fs::File::create(&part_path).await {
                Ok(f) => f,
                Err(e) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({"error": e.to_string()})),
                    )
                        .into_response();
                }
            };
            loop {
                match field.chunk().await {
                    Ok(Some(chunk)) => {
                        if let Err(e) = file.write_all(&chunk).await {
                            let _ = tokio::fs::remove_file(&part_path).await;
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                Json(json!({"error": e.to_string()})),
                            )
                                .into_response();
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        let _ = tokio::fs::remove_file(&part_path).await;
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"error": e.to_string()})),
                        )
                            .into_response();
                    }
                }
            }
            if let Err(e) = file.flush().await {
                let _ = tokio::fs::remove_file(&part_path).await;
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": e.to_string()})),
                )
                    .into_response();
            }
            staged_path = Some(part_path);
        } else if name == "field" {
            if let Ok(txt) = field.text().await {
                if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                    if let Some(t) = v.get("type").and_then(|s| s.as_str()) {
                        field_type = match t {
                            "image" | "video" | "audio" => t.to_string(),
                            _ => "file".to_string(),
                        };
                    }
                }
            }
        }
    }

    let Some(part_path) = staged_path else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "No file uploaded"})),
        )
            .into_response();
    };

    let ext = std::path::Path::new(&file_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_else(|| "bin".into());

    let mime = if content_type == "application/octet-stream" {
        mime_guess::from_ext(&ext)
            .first_or_octet_stream()
            .to_string()
    } else {
        content_type
    };

    let subdir = if mime.starts_with("image/") || field_type == "image" {
        "images"
    } else if mime.starts_with("video/") || field_type == "video" {
        "videos"
    } else if mime.starts_with("audio/") || field_type == "audio" {
        "audios"
    } else {
        "files"
    };

    let unique = format!("{}-{}.{ext}", field_type, Uuid::new_v4().simple());
    let rel_path = format!("{subdir}/{unique}");
    if !crate::paths::is_plain_relative_path(&rel_path) {
        let _ = tokio::fs::remove_file(&part_path).await;
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "Invalid file name"})),
        )
            .into_response();
    }
    let dst = tmp_dir.join(&rel_path);
    if let Some(parent) = dst.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    if let Err(e) = tokio::fs::rename(&part_path, &dst).await {
        let _ = tokio::fs::remove_file(&part_path).await;
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response();
    }

    let mut resp = Map::new();
    resp.insert("path".into(), Value::String(format!("{rel_path}#tmp")));
    resp.insert("mime".into(), Value::String(mime));
    let dst_for_dim = dst.clone();
    if let Ok(Ok(dim)) = tokio::task::spawn_blocking(move || imagesize::size(&dst_for_dim)).await {
        resp.insert("width".into(), json!(dim.width));
        resp.insert("height".into(), json!(dim.height));
    }
    Json(Value::Object(resp)).into_response()
}

pub async fn get_user_data(
    State(state): State<AppState>,
    AxumPath((session_id, _content_id, data_type, sub_id)): AxumPath<(
        String,
        String,
        String,
        String,
    )>,
) -> Response {
    let Ok(arc) = state.workspace.get_session(&session_id) else {
        return (StatusCode::NOT_FOUND, Json(json!({"success": false}))).into_response();
    };
    let key = (sub_id, data_type);
    let data = arc
        .read()
        .user_data
        .get(&key)
        .map(|entry| Value::String(entry.data.clone()))
        .unwrap_or(Value::Bool(false));
    Json(json!({ "success": true, "data": data })).into_response()
}

pub async fn set_user_data(
    State(state): State<AppState>,
    AxumPath((session_id, _content_id, data_type, sub_id)): AxumPath<(
        String,
        String,
        String,
        String,
    )>,
    body: Bytes,
) -> Response {
    let Ok(arc) = state.workspace.get_session(&session_id) else {
        return (StatusCode::NOT_FOUND, Json(json!({"success": false}))).into_response();
    };
    let raw = String::from_utf8_lossy(&body);
    let pairs = parse_form_pairs(&raw);
    let data = pairs
        .iter()
        .find(|(k, _)| k == "data")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let preload = pairs
        .iter()
        .find(|(k, _)| k == "preload")
        .map(|(_, v)| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(true);
    let key = (sub_id, data_type);
    if data == "0" {
        arc.write().user_data.remove(&key);
    } else {
        arc.write()
            .user_data
            .insert(key, crate::session::UserDataEntry { data, preload });
    }
    Json(json!({ "success": true })).into_response()
}

pub async fn reset_user_data(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
) -> Response {
    if let Ok(arc) = state.workspace.get_session(&session_id) {
        arc.write().user_data.clear();
    }
    Json(json!({ "success": true })).into_response()
}

async fn extract_library_list(req: Request) -> Vec<String> {
    let bytes = axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap_or_default();
    let raw = String::from_utf8_lossy(&bytes);
    if let Ok(val) = serde_json::from_str::<Value>(&raw) {
        if let Some(arr) = val.get("libraries").and_then(|v| v.as_array()) {
            return arr
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect();
        }
    }
    parse_form_pairs(&raw)
        .into_iter()
        .filter(|(k, _)| k == "libraries[]" || k == "libraries")
        .map(|(_, v)| v)
        .collect()
}

fn parse_form_pairs(raw: &str) -> Vec<(String, String)> {
    raw.split('&')
        .filter(|s| !s.is_empty())
        .filter_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            let dk = percent_decode_str(&k.replace('+', " "))
                .decode_utf8_lossy()
                .into_owned();
            let dv = percent_decode_str(&v.replace('+', " "))
                .decode_utf8_lossy()
                .into_owned();
            Some((dk, dv))
        })
        .collect()
}
