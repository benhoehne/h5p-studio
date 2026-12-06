use h5p_core::{DocumentSummary, LibrarySet, SavePayload, ServerHandle, WorkspaceManager};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::{DialogExt, FilePath};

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
pub fn bootstrap_app(state: State<'_, StudioState>) -> Result<BootstrapResponse, String> {
    let doc = if let Some(path) = &state.initial_file {
        state
            .workspace
            .open_h5p(path, LibrarySet::V128)
            .map_err(|e| e.to_string())?
    } else {
        state
            .workspace
            .create_new(LibrarySet::V128)
            .map_err(|e| e.to_string())?
    };
    Ok(BootstrapResponse {
        server_url: state.server.base_url.clone(),
        document: doc,
    })
}

#[tauri::command]
pub fn new_document(
    state: State<'_, StudioState>,
    library_set: LibrarySet,
    previous_session_id: Option<String>,
) -> Result<DocumentSummary, String> {
    if let Some(prev) = previous_session_id {
        let _ = state.workspace.close_session(&prev);
    }
    state
        .workspace
        .create_new(library_set)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_document(
    state: State<'_, StudioState>,
    path: String,
    library_set: LibrarySet,
    previous_session_id: Option<String>,
) -> Result<DocumentSummary, String> {
    let doc = state
        .workspace
        .open_h5p(&PathBuf::from(path), library_set)
        .map_err(|e| e.to_string())?;
    if let Some(prev) = previous_session_id {
        let _ = state.workspace.close_session(&prev);
    }
    Ok(doc)
}

#[tauri::command]
pub async fn open_document_dialog(
    app: AppHandle,
    state: State<'_, StudioState>,
    library_set: LibrarySet,
    previous_session_id: Option<String>,
) -> Result<Option<DocumentSummary>, String> {
    let picked = app
        .dialog()
        .file()
        .add_filter("H5P Package", &["h5p"])
        .blocking_pick_file();

    let Some(FilePath::Path(path)) = picked else {
        return Ok(None);
    };
    let doc = state
        .workspace
        .open_h5p(&path, library_set)
        .map_err(|e| e.to_string())?;
    if let Some(prev) = previous_session_id {
        let _ = state.workspace.close_session(&prev);
    }
    Ok(Some(doc))
}

#[tauri::command]
pub fn apply_preview_state(
    state: State<'_, StudioState>,
    session_id: String,
    payload: SavePayload,
) -> Result<DocumentSummary, String> {
    state
        .workspace
        .apply_editor_state(&session_id, payload)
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
    state: State<'_, StudioState>,
    session_id: String,
    payload: SavePayload,
    suggested_name: Option<String>,
) -> Result<Option<DocumentSummary>, String> {
    let mut dialog = app.dialog().file().add_filter("H5P Package", &["h5p"]);
    if let Some(name) = suggested_name {
        let fname = if name.ends_with(".h5p") {
            name
        } else {
            format!("{name}.h5p")
        };
        dialog = dialog.set_file_name(fname);
    }
    let Some(FilePath::Path(mut path)) = dialog.blocking_save_file() else {
        return Ok(None);
    };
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
