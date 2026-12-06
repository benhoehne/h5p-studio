use h5p_core::{DocumentSummary, LibrarySet, SavePayload, ServerHandle, WorkspaceManager};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

pub struct StudioState {
    pub workspace: Arc<WorkspaceManager>,
    pub server: ServerHandle,
    pub initial_file: Arc<Mutex<Option<PathBuf>>>,
    pub window_sessions: Arc<Mutex<HashMap<String, String>>>,
    pub closing_windows: Mutex<HashSet<String>>,
    pub quitting: AtomicBool,
}

impl StudioState {
    /// Returns the existing session for `label` if present, or opens/creates one and stores it.
    pub fn get_or_create_window_session(
        workspace: &WorkspaceManager,
        window_sessions: &Mutex<HashMap<String, String>>,
        initial_file: &Mutex<Option<PathBuf>>,
        label: &str,
    ) -> Result<DocumentSummary, String> {
        if let Some(existing_sid) = window_sessions.lock().unwrap().get(label).cloned() {
            if let Ok(summary) = workspace.session_summary(&existing_sid) {
                return Ok(summary);
            }
        }
        let initial = initial_file.lock().unwrap().take();
        let doc = if let Some(path) = initial {
            workspace
                .open_h5p(&path, LibrarySet::V128)
                .map_err(|e| e.to_string())?
        } else {
            workspace
                .create_new(LibrarySet::V128)
                .map_err(|e| e.to_string())?
        };
        window_sessions
            .lock()
            .unwrap()
            .insert(label.to_string(), doc.session_id.clone());
        Ok(doc)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResponse {
    pub server_url: String,
    pub document: DocumentSummary,
}

#[tauri::command]
pub async fn bootstrap_app(
    window: WebviewWindow,
    state: State<'_, StudioState>,
) -> Result<BootstrapResponse, String> {
    let label = window.label().to_string();
    let workspace = state.workspace.clone();
    let window_sessions = state.window_sessions.clone();
    let initial_file = state.initial_file.clone();
    let doc = tauri::async_runtime::spawn_blocking(move || {
        StudioState::get_or_create_window_session(
            &workspace,
            &window_sessions,
            &initial_file,
            &label,
        )
    })
    .await
    .map_err(|e| format!("Failed to join bootstrap task: {e}"))??;

    Ok(BootstrapResponse {
        server_url: state.server.base_url.clone(),
        document: doc,
    })
}

#[tauri::command]
pub async fn new_document(
    window: WebviewWindow,
    state: State<'_, StudioState>,
    library_set: LibrarySet,
    previous_session_id: Option<String>,
) -> Result<DocumentSummary, String> {
    let label = window.label().to_string();
    let prev =
        previous_session_id.or_else(|| state.window_sessions.lock().unwrap().get(&label).cloned());
    if let Some(prev_id) = prev {
        let _ = state.workspace.close_session(&prev_id).await;
    }
    let workspace = state.workspace.clone();
    let doc = tauri::async_runtime::spawn_blocking(move || workspace.create_new(library_set))
        .await
        .map_err(|e| format!("Failed to join new_document task: {e}"))?
        .map_err(|e| e.to_string())?;
    state
        .window_sessions
        .lock()
        .unwrap()
        .insert(label, doc.session_id.clone());
    Ok(doc)
}

#[tauri::command]
pub async fn open_document(
    window: WebviewWindow,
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
    let label = window.label().to_string();
    let prev =
        previous_session_id.or_else(|| state.window_sessions.lock().unwrap().get(&label).cloned());
    state
        .window_sessions
        .lock()
        .unwrap()
        .insert(label, doc.session_id.clone());
    if let Some(prev_id) = prev {
        let _ = state.workspace.close_session(&prev_id).await;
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
    let label = window.label().to_string();
    let prev =
        previous_session_id.or_else(|| state.window_sessions.lock().unwrap().get(&label).cloned());
    state
        .window_sessions
        .lock()
        .unwrap()
        .insert(label, doc.session_id.clone());
    if let Some(prev_id) = prev {
        let _ = state.workspace.close_session(&prev_id).await;
    }
    tracing::info!(
        "open_document_dialog opened session_id={} main_library={:?}",
        doc.session_id,
        doc.main_library
    );
    Ok(Some(doc))
}

#[tauri::command]
pub async fn confirm_unsaved(
    app: AppHandle,
    window: WebviewWindow,
    title: String,
) -> Result<String, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .message(format!("Do you want to save the changes to \"{title}\"?"))
        .title("Unsaved Changes")
        .kind(MessageDialogKind::Warning)
        .parent(&window)
        .buttons(MessageDialogButtons::YesNoCancelCustom(
            "Save".into(),
            "Don't Save".into(),
            "Cancel".into(),
        ))
        .show_with_result(move |res| {
            let _ = tx.send(res);
        });

    let res = rx
        .await
        .map_err(|_| "Confirmation dialog closed unexpectedly".to_string())?;
    let choice = match res {
        MessageDialogResult::Yes | MessageDialogResult::Ok => "save",
        MessageDialogResult::No => "discard",
        MessageDialogResult::Custom(ref s) if s == "Save" => "save",
        MessageDialogResult::Custom(ref s) if s == "Don't Save" => "discard",
        _ => "cancel",
    };
    Ok(choice.to_string())
}

#[tauri::command]
pub async fn close_window(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
) -> Result<(), String> {
    let label = window.label().to_string();
    state.closing_windows.lock().unwrap().insert(label.clone());
    let sid = state.window_sessions.lock().unwrap().remove(&label);
    if let Some(sid) = sid {
        let _ = state.workspace.close_session(&sid).await;
    }
    let _ = window.destroy();
    state.closing_windows.lock().unwrap().remove(&label);

    if state.quitting.load(Ordering::SeqCst) {
        let next_label = state.window_sessions.lock().unwrap().keys().next().cloned();
        if let Some(next) = next_label {
            if let Some(win) = app.get_webview_window(&next) {
                let _ = win.emit("close-requested", ());
            }
        } else {
            app.exit(0);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn cancel_quit(state: State<'_, StudioState>) {
    state.quitting.store(false, Ordering::SeqCst);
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

#[cfg(test)]
mod tests {
    use super::*;
    use h5p_core::{CoreAssetManifest, H5pAssetPaths};

    #[test]
    fn bootstrap_for_window_returns_same_session_on_second_call() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../h5p-core/tests/data");
        let paths = H5pAssetPaths {
            core_dir: root.join("core"),
            editor_dir: root.join("editor"),
            classic_libraries_dir: root.join("libraries"),
            v128_libraries_dir: Some(root.join("libraries-v128")),
            user_libraries_dir: None,
        };
        let manifest = CoreAssetManifest::embedded_v128().unwrap();
        let ws = WorkspaceManager::new(paths, manifest).unwrap();
        let sessions = Mutex::new(HashMap::new());
        let initial = Mutex::new(None);

        let first = StudioState::get_or_create_window_session(&ws, &sessions, &initial, "main")
            .expect("first bootstrap");
        let second = StudioState::get_or_create_window_session(&ws, &sessions, &initial, "main")
            .expect("second bootstrap");
        assert_eq!(first.session_id, second.session_id);
    }
}
