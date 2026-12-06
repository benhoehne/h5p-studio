use h5p_core::{DocumentSummary, LibrarySet, SavePayload, ServerHandle, WorkspaceManager};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

pub struct StudioState {
    pub workspace: Arc<WorkspaceManager>,
    pub server: ServerHandle,
    pub initial_file: Option<PathBuf>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResponse {
    pub server_url: String,
    pub document: DocumentSummary,
}

#[tauri::command]
pub async fn bootstrap_app(state: State<'_, StudioState>) -> Result<BootstrapResponse, String> {
    let workspace = state.workspace.clone();
    let initial_file = state.initial_file.clone();
    let doc = tauri::async_runtime::spawn_blocking(move || {
        if let Some(path) = &initial_file {
            workspace.open_h5p(path, LibrarySet::V128)
        } else {
            workspace.create_new(LibrarySet::V128)
        }
    })
    .await
    .map_err(|e| format!("Failed to join bootstrap task: {e}"))?
    .map_err(|e| e.to_string())?;
    Ok(BootstrapResponse {
        server_url: state.server.base_url.clone(),
        document: doc,
    })
}

#[tauri::command]
pub async fn new_document(
    state: State<'_, StudioState>,
    library_set: LibrarySet,
    previous_session_id: Option<String>,
) -> Result<DocumentSummary, String> {
    let workspace = state.workspace.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(prev) = previous_session_id {
            let _ = workspace.close_session(&prev);
        }
        workspace.create_new(library_set)
    })
    .await
    .map_err(|e| format!("Failed to join new_document task: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_document(
    state: State<'_, StudioState>,
    path: String,
    library_set: LibrarySet,
    previous_session_id: Option<String>,
) -> Result<DocumentSummary, String> {
    tracing::info!("open_document requested: path={path} library_set={library_set:?}");
    let workspace = state.workspace.clone();
    let path_buf = PathBuf::from(&path);
    let doc =
        tauri::async_runtime::spawn_blocking(move || workspace.open_h5p(&path_buf, library_set))
            .await
            .map_err(|e| format!("Failed to join open task: {e}"))?
            .map_err(|e| {
                tracing::warn!("open_document failed for {path}: {e}");
                e.to_string()
            })?;
    if let Some(prev) = previous_session_id {
        let _ = state.workspace.close_session(&prev);
    }
    tracing::info!(
        "open_document succeeded: session_id={} main_library={:?}",
        doc.session_id,
        doc.main_library
    );
    Ok(doc)
}

#[tauri::command]
pub async fn open_document_dialog(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
    library_set: LibrarySet,
    previous_session_id: Option<String>,
) -> Result<Option<DocumentSummary>, String> {
    tracing::info!("open_document_dialog invoked (library_set={library_set:?})");
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_parent(&window)
        .add_filter("H5P Package", &["h5p"])
        .pick_file(move |picked| {
            let _ = tx.send(picked);
        });

    let picked = rx
        .await
        .map_err(|_| "Open file dialog closed unexpectedly".to_string())?;
    let Some(file_path) = picked else {
        tracing::info!("open_document_dialog canceled by user");
        return Ok(None);
    };
    let path = file_path.into_path().map_err(|e| {
        tracing::warn!("open_document_dialog could not convert selected file to path: {e}");
        format!("Selected file is not a local path: {e}")
    })?;
    tracing::info!("open_document_dialog selected path: {}", path.display());

    let workspace = state.workspace.clone();
    let open_path = path.clone();
    let doc =
        tauri::async_runtime::spawn_blocking(move || workspace.open_h5p(&open_path, library_set))
            .await
            .map_err(|e| format!("Failed to join open task: {e}"))?
            .map_err(|e| {
                tracing::warn!("open_document_dialog failed for {}: {e}", path.display());
                e.to_string()
            })?;
    if let Some(prev) = previous_session_id {
        let _ = state.workspace.close_session(&prev);
    }
    tracing::info!(
        "open_document_dialog opened session_id={} main_library={:?}",
        doc.session_id,
        doc.main_library
    );
    Ok(Some(doc))
}

#[tauri::command]
pub async fn apply_preview_state(
    state: State<'_, StudioState>,
    session_id: String,
    payload: SavePayload,
) -> Result<DocumentSummary, String> {
    let workspace = state.workspace.clone();
    tauri::async_runtime::spawn_blocking(move || workspace.apply_editor_state(&session_id, payload))
        .await
        .map_err(|e| format!("Failed to join preview task: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_document(
    state: State<'_, StudioState>,
    session_id: String,
    payload: SavePayload,
) -> Result<DocumentSummary, String> {
    state
        .workspace
        .save_session(&session_id, payload, None)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_document_as_dialog(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
    session_id: String,
    payload: SavePayload,
    suggested_name: Option<String>,
) -> Result<Option<DocumentSummary>, String> {
    let mut dialog = app
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("H5P Package", &["h5p"]);
    if let Some(name) = suggested_name {
        let fname = if name.ends_with(".h5p") {
            name
        } else {
            format!("{name}.h5p")
        };
        dialog = dialog.set_file_name(fname);
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    dialog.save_file(move |picked| {
        let _ = tx.send(picked);
    });
    let picked = rx
        .await
        .map_err(|_| "Save file dialog closed unexpectedly".to_string())?;
    let Some(file_path) = picked else {
        return Ok(None);
    };
    let mut path = file_path
        .into_path()
        .map_err(|e| format!("Selected save target is not a local path: {e}"))?;
    if path.extension().is_none() {
        path.set_extension("h5p");
    }
    let summary = state
        .workspace
        .save_session(&session_id, payload, Some(path))
        .await
        .map_err(|e| e.to_string())?;
    Ok(Some(summary))
}

#[tauri::command]
pub fn switch_library_set(
    state: State<'_, StudioState>,
    session_id: String,
    library_set: LibrarySet,
) -> Result<DocumentSummary, String> {
    state
        .workspace
        .set_library_set(&session_id, library_set)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_dirty(
    state: State<'_, StudioState>,
    session_id: String,
    dirty: bool,
) -> Result<(), String> {
    state
        .workspace
        .set_dirty(&session_id, dirty)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reset_learner_state(
    state: State<'_, StudioState>,
    session_id: String,
) -> Result<(), String> {
    state
        .workspace
        .reset_user_data(&session_id)
        .map_err(|e| e.to_string())
}
