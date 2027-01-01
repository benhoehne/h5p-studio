use crate::hub::InstallableState;
use crate::libraries::{InstalledLibrary, LibraryStore};
use crate::package::find_editor_addons;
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
    pub id: Option<String>,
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
    let (view, has_main_library) = {
        let s = session_arc.read();
        (
            Arc::clone(&s.library_view),
            !s.h5p_json.main_library.is_empty(),
        )
    };

    match action {
        "content-type-cache" => {
            handle_content_type_cache(state, session_id, view, has_main_library).await
        }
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
    let hub_enabled = state.workspace.hub_config().base_url.is_some();
    let hub_items = state.workspace.hub_cached_content_types();

    let mut local_by_machine: HashMap<String, &InstalledLibrary> = HashMap::new();
    for lib in LibraryStore::latest_by_machine(view) {
        if lib.meta.runnable {
            local_by_machine.insert(lib.id.machine_name.clone(), lib);
        }
    }

    let mut libs: Vec<Value> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    for ct in &hub_items {
        let installable = state.workspace.installability(&ct.id);
        let refused = installable.state == InstallableState::No;
        let local = local_by_machine.get(&ct.id).copied();
        let installed = local.is_some();
        let is_up_to_date = match local {
            Some(l) => {
                (l.id.major_version, l.id.minor_version, l.meta.patch_version)
                    >= (ct.version.major, ct.version.minor, ct.version.patch)
            }
            None => false,
        };
        let can_install = hub_enabled && !refused && (!installed || !is_up_to_date);
        let icon = ct.icon.clone().or_else(|| {
            local.and_then(|l| {
                l.has_file("icon.svg").then(|| {
                    state.prefixed(&format!(
                        "/h5p/libraries/{session_id}/{}/icon.svg",
                        l.id.folder_name()
                    ))
                })
            })
        });
        let title = if !ct.title.is_empty() {
            ct.title.clone()
        } else if let Some(l) = local {
            l.meta.title.clone()
        } else {
            ct.id.clone()
        };

        // The editor's hub page leaves out a type that needs a newer core or is restricted. It is
        // sent without these marks and says itself why it can't be installed.
        let core = (manifest.core_api_major, manifest.core_api_minor);
        let needed = ct.core_api_version_needed.as_ref();
        let (core_major, core_minor) =
            needed.map_or(core, |needed| (needed.major, needed.minor).min(core));
        let (summary, description) = if refused && !installed {
            let note = format!("Can't be installed: {}", installable.message);
            (note.clone(), format!("{note}\n{}", ct.description))
        } else {
            (ct.summary.clone(), ct.description.clone())
        };

        let mut entry = json!({
            "machineName": ct.id,
            "majorVersion": ct.version.major,
            "minorVersion": ct.version.minor,
            "patchVersion": ct.version.patch,
            "h5pMajorVersion": core_major,
            "h5pMinorVersion": core_minor,
            "title": title,
            "summary": summary,
            "description": description,
            "owner": ct.owner,
            "icon": icon,
            "createdAt": ct.created_at,
            "updatedAt": ct.updated_at,
            "isRecommended": ct.is_recommended,
            "popularity": ct.popularity,
            "screenshots": ct.screenshots,
            "license": ct.license,
            "example": ct.example,
            "tutorial": ct.tutorial,
            "keywords": ct.keywords,
            "categories": ct.categories,
            "installed": installed,
            "isUpToDate": is_up_to_date,
            "canInstall": can_install,
            "restricted": false,
            "installable": installable
        });
        if let (Some(l), Some(obj)) = (local, entry.as_object_mut()) {
            obj.insert("localMajorVersion".into(), json!(l.id.major_version));
            obj.insert("localMinorVersion".into(), json!(l.id.minor_version));
            obj.insert("localPatchVersion".into(), json!(l.meta.patch_version));
        }
        seen.insert(ct.id.clone());
        libs.push(entry);
    }

    for lib in LibraryStore::latest_by_machine(view) {
        if !lib.meta.runnable || seen.contains(&lib.id.machine_name) {
            continue;
        }
        let icon = lib.has_file("icon.svg").then(|| {
            state.prefixed(&format!(
                "/h5p/libraries/{session_id}/{}/icon.svg",
                lib.id.folder_name()
            ))
        });
        libs.push(json!({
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
            // An installed library can be used, whatever the hub says.
            "restricted": false,
            "installable": state.workspace.installability(&lib.id.machine_name)
        }));
    }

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
    has_main_library: bool,
) -> Response {
    // Only wait for a cold remote Hub fetch when opening a blank document (Hub browser).
    // Existing `.h5p` documents already know their mainLibrary and must open immediately
    // without blocking on remote network I/O!
    if !has_main_library {
        state.workspace.ensure_hub_registry_loaded().await;
    }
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

/// Appends a library's preloaded CSS and JS URLs, skipping URLs already listed.
fn push_library_assets(
    state: &AppState,
    session_id: &str,
    lib: &InstalledLibrary,
    css: &mut Vec<String>,
    js: &mut Vec<String>,
) {
    let dir = lib.id.folder_name();
    let lv = format!(
        "{}.{}.{}",
        lib.id.major_version, lib.id.minor_version, lib.meta.patch_version
    );
    for style in &lib.meta.preloaded_css {
        let u = state.prefixed(&format!(
            "/h5p/libraries/{session_id}/{dir}/{}?version={lv}",
            style.path
        ));
        if !css.contains(&u) {
            css.push(u);
        }
    }
    for script in &lib.meta.preloaded_js {
        let u = state.prefixed(&format!(
            "/h5p/libraries/{session_id}/{dir}/{}?version={lv}",
            script.path
        ));
        if !js.contains(&u) {
            js.push(u);
        }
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

    let cache_key = format!(
        "{session_id}:{}:{lang}:{}",
        req_id.folder_name(),
        default_lang.as_deref().unwrap_or("")
    );
    if let Some(cached) = state.workspace.get_cached_library_meta(&cache_key) {
        let mut res = Json(cached).into_response();
        res.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("private, max-age=60"),
        );
        return res;
    }

    let state_for_cache = state.clone();
    let cache_key_store = cache_key.clone();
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
            push_library_assets(&state, &session_id, dep, &mut css, &mut js);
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

        // Editor add-ons (e.g. H5P.MathDisplay for the Drag & Drop editor) come after the
        // library's own assets, with their dependencies first. The library-meta cache is cleared
        // whenever the session's library view changes, so a later install is picked up.
        let addons = find_editor_addons(&lib.id.machine_name, &view);
        if !addons.is_empty() {
            let (addon_deps, missing_addon_deps) =
                LibraryStore::collect_dependencies(&view, &addons, false, false);
            for id in &missing_addon_deps {
                tracing::warn!(session_id = %session_id, library = %id, "Missing dependency of an editor add-on");
            }
            for dep in &addon_deps {
                push_library_assets(&state, &session_id, dep, &mut css, &mut js);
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
        Ok(Ok(val)) => {
            state_for_cache
                .workspace
                .insert_cached_library_meta(cache_key_store, val.clone());
            let mut res = Json(val).into_response();
            res.headers_mut().insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("private, max-age=60"),
            );
            res
        }
        Ok(Err((status, err_json))) => (status, Json(err_json)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}
