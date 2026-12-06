use crate::libraries::{InstalledLibrary, LibraryStore};
use crate::server::AppState;
use crate::types::LibraryId;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub use super::ajax_post::{get_user_data, handle_post_ajax, reset_user_data, set_user_data};

#[derive(Debug, Deserialize, Default)]
pub struct AjaxQuery {
    pub action: Option<String>,
    #[serde(rename = "machineName")]
    pub machine_name: Option<String>,
    #[serde(rename = "majorVersion")]
    pub major_version: Option<u32>,
    #[serde(rename = "minorVersion")]
    pub minor_version: Option<u32>,
    pub language: Option<String>,
    #[serde(rename = "default-language")]
    pub default_language: Option<String>,
}

pub async fn handle_get_ajax(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
    Query(q): Query<AjaxQuery>,
) -> Response {
    let Ok(session_arc) = state.workspace.get_session(&session_id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "Session not found"})),
        )
            .into_response();
    };
    let action = q.action.as_deref().unwrap_or("");
    let view = Arc::clone(&session_arc.read().library_view);

    match action {
        "content-type-cache" => handle_content_type_cache(state, session_id, view).await,
        "content-hub-metadata-cache" => Json(json!({
            "success": true,
            "data": { "levels": [], "disciplines": [], "languages": [], "licenses": [] }
        }))
        .into_response(),
        "libraries" => handle_get_library(state, session_id, view, q).await,
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("Unsupported GET action: {action}")})),
        )
            .into_response(),
    }
}

pub(crate) fn build_content_type_cache_json(
    state: &AppState,
    session_id: &str,
    view: &HashMap<LibraryId, InstalledLibrary>,
) -> Value {
    let manifest = &state.workspace.manifest;
    let libs: Vec<Value> = LibraryStore::latest_by_machine(view)
        .into_iter()
        .filter(|lib| lib.meta.runnable)
        .map(|lib| {
            let icon = lib.has_file("icon.svg").then(|| {
                state.prefixed(&format!(
                    "/h5p/libraries/{session_id}/{}/icon.svg",
                    lib.id.folder_name()
                ))
            });
            json!({
                "machineName": lib.id.machine_name,
                "majorVersion": lib.id.major_version,
                "minorVersion": lib.id.minor_version,
                "patchVersion": lib.meta.patch_version,
                "localMajorVersion": lib.id.major_version,
                "localMinorVersion": lib.id.minor_version,
                "localPatchVersion": lib.meta.patch_version,
                "title": lib.meta.title,
                "description": "",
                "owner": lib.meta.author.clone().unwrap_or_default(),
                "icon": icon,
                "installed": true,
                "isUpToDate": true,
                "canInstall": false,
                "restricted": false
            })
        })
        .collect();

    json!({
        "outdated": false,
        "libraries": libs,
        "recentlyUsed": [],
        "apiVersion": { "major": manifest.core_api_major, "minor": manifest.core_api_minor },
        "details": null
    })
}

async fn handle_content_type_cache(
    state: AppState,
    session_id: String,
    view: Arc<HashMap<LibraryId, InstalledLibrary>>,
) -> Response {
    let body = tokio::task::spawn_blocking(move || {
        build_content_type_cache_json(&state, &session_id, &view)
    })
    .await;

    match body {
        Ok(val) => Json(val).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

async fn handle_get_library(
    state: AppState,
    session_id: String,
    view: Arc<HashMap<LibraryId, InstalledLibrary>>,
    q: AjaxQuery,
) -> Response {
    let (Some(machine), Some(major), Some(minor)) =
        (q.machine_name, q.major_version, q.minor_version)
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "Missing machineName/majorVersion/minorVersion"})),
        )
            .into_response();
    };
    let req_id = LibraryId::new(machine, major, minor);
    let lang = q.language.unwrap_or_else(|| "en".to_string());
    let default_lang = q.default_language;

    let result = tokio::task::spawn_blocking(move || {
        let Some(lib) = LibraryStore::resolve(&view, &req_id) else {
            return Err((
                StatusCode::NOT_FOUND,
                json!({"error": format!("Library not found: {req_id}")}),
            ));
        };

        let semantics = lib.read_semantics().unwrap_or_else(|_| json!([]));
        let language_raw = lib.read_language_raw(&lang);
        let default_lang_raw = default_lang
            .as_deref()
            .and_then(|dl| lib.read_language_raw(dl));

        let (deps, missing_deps) =
            LibraryStore::collect_dependencies(&view, &[lib.id.clone()], true, false);
        for id in &missing_deps {
            tracing::warn!(session_id = %session_id, library = %id, "Missing dependency while serving library metadata");
        }
        let mut css = Vec::new();
        let mut js = Vec::new();
        let mut translations = Map::new();

        for dep in &deps {
            let dir = dep.id.folder_name();
            let lv = format!(
                "{}.{}.{}",
                dep.id.major_version, dep.id.minor_version, dep.meta.patch_version
            );
            for style in &dep.meta.preloaded_css {
                let u = state.prefixed(&format!(
                    "/h5p/libraries/{session_id}/{dir}/{}?version={lv}",
                    style.path
                ));
                if !css.contains(&u) {
                    css.push(u);
                }
            }
            for script in &dep.meta.preloaded_js {
                let u = state.prefixed(&format!(
                    "/h5p/libraries/{session_id}/{dir}/{}?version={lv}",
                    script.path
                ));
                if !js.contains(&u) {
                    js.push(u);
                }
            }
            if let Some(raw) = dep
                .read_language_raw(&lang)
                .or_else(|| dep.read_language_raw("en"))
            {
                if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                    if parsed.get("libraryStrings").is_some() {
                        translations.insert(dep.id.machine_name.clone(), parsed);
                    }
                }
            }
        }

        let upgrades_script = lib.has_file("upgrades.js").then(|| {
            state.prefixed(&format!(
                "/h5p/libraries/{session_id}/{}/upgrades.js",
                lib.id.folder_name()
            ))
        });

        Ok(json!({
            "name": lib.id.machine_name,
            "version": { "major": lib.id.major_version, "minor": lib.id.minor_version },
            "title": lib.meta.title,
            "semantics": semantics,
            "language": language_raw,
            "defaultLanguage": default_lang_raw,
            "languages": lib.list_languages(),
            "javascript": js,
            "css": css,
            "translations": translations,
            "upgradesScript": upgrades_script
        }))
    })
    .await;

    match result {
        Ok(Ok(val)) => Json(val).into_response(),
        Ok(Err((status, err_json))) => (status, Json(err_json)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}
