use crate::menu;
use crate::settings::{AppSettings, WindowBounds};
use crate::windows::{
    capture_window_bounds, choose_open_target, spawn_document_window, OpenTarget, WindowDocInfo,
};
use h5p_core::{
    DocumentSummary, InstalledLibraryInfo, LibraryCandidate, LibrarySet, RecoverableSession,
    SavePayload, ServerHandle, WorkspaceManager,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};
use tauri_plugin_updater::UpdaterExt;

/// What a window starts with.
pub struct WindowStart {
    pub document: DocumentSummary,
    /// Why the file the window was started with could not be opened; the document is then a new one.
    pub open_error: Option<String>,
    /// Further queued files, each for a window of its own.
    pub queued: Vec<PathBuf>,
}

/// The message for a file that cannot be opened.
fn open_failure(path: &Path, reason: impl std::fmt::Display) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    format!("Could not open \"{}\": {reason}", name.to_string_lossy())
}

fn window_info(label: String, doc: DocumentSummary) -> WindowDocInfo {
    WindowDocInfo {
        label,
        source_path: doc.source_path.map(PathBuf::from),
        dirty: doc.dirty,
        has_content_type: doc.main_library.is_some(),
    }
}

pub struct StudioState {
    pub workspace: Arc<WorkspaceManager>,
    pub server: ServerHandle,
    pub pending_open_files: Arc<Mutex<VecDeque<PathBuf>>>,
    pub window_initial_files: Arc<Mutex<HashMap<String, PathBuf>>>,
    pub window_sessions: Arc<Mutex<HashMap<String, String>>>,
    pub closing_windows: Mutex<HashSet<String>>,
    pub window_counter: AtomicUsize,
    pub quitting: AtomicBool,
    pub recoverable: Mutex<Vec<RecoverableSession>>,
    pub recovery_offered: AtomicBool,
    pub settings_path: PathBuf,
    pub settings: Mutex<AppSettings>,
}

impl StudioState {
    pub fn current_library_set(&self) -> LibrarySet {
        LibrarySet::V128
    }

    pub fn saved_window_bounds(&self) -> Option<WindowBounds> {
        self.settings.lock().unwrap().window_bounds.clone()
    }

    pub fn save_window_bounds_from(&self, window: &WebviewWindow) {
        if let Some(bounds) = capture_window_bounds(window) {
            let mut s = self.settings.lock().unwrap();
            s.window_bounds = Some(bounds);
            let _ = s.save_atomic(&self.settings_path);
        }
    }

    pub fn record_recent_and_refresh_menu(&self, app: &AppHandle, path: &Path) {
        let recents = {
            let mut s = self.settings.lock().unwrap();
            s.record_recent_file(path);
            let list = s.prune_missing_recents();
            let _ = s.save_atomic(&self.settings_path);
            list
        };
        if let Ok(new_menu) = menu::build_menu(app, &recents) {
            let _ = app.set_menu(new_menu);
        }
    }

    pub fn clear_recent_files(&self, app: &AppHandle) {
        {
            let mut s = self.settings.lock().unwrap();
            s.recent_files.clear();
            let _ = s.save_atomic(&self.settings_path);
        }
        if let Ok(new_menu) = menu::build_menu(app, &[]) {
            let _ = app.set_menu(new_menu);
        }
    }
    pub fn next_window_label(&self) -> String {
        let n = self.window_counter.fetch_add(1, Ordering::SeqCst);
        format!("doc-{n}")
    }

    pub fn session_id_for_window(&self, label: &str) -> Result<String, String> {
        self.window_sessions
            .lock()
            .unwrap()
            .get(label)
            .cloned()
            .ok_or_else(|| format!("No active session for window `{label}`"))
    }

    pub fn collect_window_infos(&self) -> Vec<WindowDocInfo> {
        let pairs: Vec<(String, String)> = self
            .window_sessions
            .lock()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        pairs
            .into_iter()
            .filter_map(|(label, sid)| {
                let summary = self.workspace.session_summary(&sid).ok()?;
                Some(window_info(label, summary))
            })
            .collect()
    }

    /// Returns the existing session for `label` if present, or opens a pre-assigned/queued file
    /// (or creates a blank document), records `label -> session_id`, and returns any remaining
    /// queued paths that should spawn additional windows. A file that cannot be opened gives a
    /// blank document and the reason.
    #[allow(dead_code)]
    pub fn get_or_create_window_session(
        workspace: &WorkspaceManager,
        window_sessions: &Mutex<HashMap<String, String>>,
        window_initial_files: &Mutex<HashMap<String, PathBuf>>,
        pending_open_files: &Mutex<VecDeque<PathBuf>>,
        label: &str,
    ) -> Result<WindowStart, String> {
        Self::get_or_create_window_session_with_libset(
            workspace,
            window_sessions,
            window_initial_files,
            pending_open_files,
            label,
            LibrarySet::V128,
        )
    }

    pub fn get_or_create_window_session_with_libset(
        workspace: &WorkspaceManager,
        window_sessions: &Mutex<HashMap<String, String>>,
        window_initial_files: &Mutex<HashMap<String, PathBuf>>,
        pending_open_files: &Mutex<VecDeque<PathBuf>>,
        label: &str,
        library_set: LibrarySet,
    ) -> Result<WindowStart, String> {
        if let Some(existing_sid) = window_sessions.lock().unwrap().get(label).cloned() {
            if let Ok(summary) = workspace.session_summary(&existing_sid) {
                return Ok(WindowStart {
                    document: summary,
                    open_error: None,
                    queued: Vec::new(),
                });
            }
        }
        let assigned = window_initial_files
            .lock()
            .unwrap()
            .remove(label)
            .or_else(|| pending_open_files.lock().unwrap().pop_front());
        let mut open_error = None;
        let opened = assigned.and_then(|path| {
            workspace
                .open_h5p(&path, library_set)
                .map_err(|e| open_error = Some(open_failure(&path, e)))
                .ok()
        });
        let doc = match opened {
            Some(doc) => doc,
            None => workspace
                .create_new(library_set)
                .map_err(|e| e.to_string())?,
        };
        window_sessions
            .lock()
            .unwrap()
            .insert(label.to_string(), doc.session_id.clone());
        let queued = pending_open_files.lock().unwrap().drain(..).collect();
        Ok(WindowStart {
            document: doc,
            open_error,
            queued,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResponse {
    pub server_url: String,
    pub document: DocumentSummary,
    pub settings: AppSettings,
    /// The address behind "Official H5P Hub" in the settings.
    pub official_hub_url: &'static str,
    /// Why the file the window was started with could not be opened; the document is then a new one.
    pub open_error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub library_set: Option<LibrarySet>,
    pub default_view_mode: Option<String>,
    pub editor_width: Option<String>,
    pub editor_language: Option<String>,
    pub library_import_policy: Option<String>,
    pub hub_url: Option<String>,
    pub auto_check_updates: Option<bool>,
    pub split_ratio: Option<f64>,
}

#[tauri::command]
pub fn update_settings(
    state: State<'_, StudioState>,
    patch: SettingsPatch,
) -> Result<AppSettings, String> {
    let mut s = state.settings.lock().unwrap();
    if let Some(ls) = patch.library_set {
        s.library_set = ls;
    }
    if let Some(mode) = patch.default_view_mode {
        if matches!(mode.as_str(), "edit" | "preview" | "split") {
            s.default_view_mode = mode;
        }
    }
    if let Some(w) = patch.editor_width {
        s.editor_width = w;
    }
    if let Some(lang) = patch.editor_language {
        s.editor_language = lang;
    }
    if let Some(policy) = patch.library_import_policy {
        if matches!(policy.as_str(), "ask" | "auto" | "never") {
            s.library_import_policy = policy;
        }
    }
    if let Some(raw_hub) = patch.hub_url {
        let cfg = state
            .workspace
            .set_hub_config(Some(&raw_hub), Some(s.hub_site_uuid.clone()))
            .map_err(|e| e.to_string())?;
        s.hub_url = cfg.base_url.unwrap_or_default();
    }
    if let Some(auto) = patch.auto_check_updates {
        s.auto_check_updates = auto;
    }
    if let Some(r) = patch.split_ratio {
        if (0.2..=0.8).contains(&r) {
            s.split_ratio = r;
        }
    }
    s.save_atomic(&state.settings_path)
        .map_err(|e| e.to_string())?;
    Ok(s.clone())
}

#[tauri::command]
pub async fn bootstrap_app(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
) -> Result<BootstrapResponse, String> {
    let label = window.label().to_string();
    let workspace = state.workspace.clone();
    let window_sessions = state.window_sessions.clone();
    let window_initial_files = state.window_initial_files.clone();
    let pending_open_files = state.pending_open_files.clone();
    let default_lib_set = state.current_library_set();
    let start = tauri::async_runtime::spawn_blocking(move || {
        StudioState::get_or_create_window_session_with_libset(
            &workspace,
            &window_sessions,
            &window_initial_files,
            &pending_open_files,
            &label,
            default_lib_set,
        )
    })
    .await
    .map_err(|e| format!("Failed to join bootstrap task: {e}"))??;

    let doc = start.document;
    if let Some(src) = &doc.source_path {
        state.record_recent_and_refresh_menu(&app, Path::new(src));
    }

    let bounds = state.saved_window_bounds();
    for path in start.queued {
        let next_label = state.next_window_label();
        state
            .window_initial_files
            .lock()
            .unwrap()
            .insert(next_label.clone(), path);
        let _ = spawn_document_window(&app, &next_label, bounds.as_ref());
    }

    let settings = state.settings.lock().unwrap().clone();
    Ok(BootstrapResponse {
        server_url: state.server.base_url.clone(),
        document: doc,
        settings,
        official_hub_url: h5p_core::OFFICIAL_HUB_URL,
        open_error: start.open_error,
    })
}

pub async fn open_path_in_app(
    app: &AppHandle,
    asking_label: Option<&str>,
    path: PathBuf,
    library_set: LibrarySet,
) -> Result<(), String> {
    let state = app.state::<StudioState>();
    let infos = state.collect_window_infos();
    match choose_open_target(&infos, asking_label, &path) {
        OpenTarget::Focus(label) => {
            if let Some(win) = app.get_webview_window(&label) {
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
            Ok(())
        }
        OpenTarget::Reuse(label) => {
            let workspace = state.workspace.clone();
            let open_path = path.clone();
            let doc = tauri::async_runtime::spawn_blocking(move || {
                workspace.open_h5p(&open_path, library_set)
            })
            .await
            .map_err(|e| format!("Failed to join open task: {e}"))?;
            let doc = match doc {
                Ok(doc) => doc,
                Err(e) => {
                    // Shown here because the menu, drag and drop and the system have no one
                    // else to tell.
                    let message = open_failure(&path, e);
                    let _ = app.emit_to(&label, "open-failed", &message);
                    return Err(message);
                }
            };
            let prev = state
                .window_sessions
                .lock()
                .unwrap()
                .insert(label.clone(), doc.session_id.clone());
            if let Some(prev_id) = prev {
                let _ = state.workspace.close_session(&prev_id).await;
            }
            state.record_recent_and_refresh_menu(app, &path);
            let _ = app.emit_to(&label, "document-loaded", &doc);
            if let Some(win) = app.get_webview_window(&label) {
                let _ = win.set_focus();
            }
            Ok(())
        }
        OpenTarget::NewWindow => {
            let next_label = state.next_window_label();
            state
                .window_initial_files
                .lock()
                .unwrap()
                .insert(next_label.clone(), path);
            let bounds = state.saved_window_bounds();
            spawn_document_window(app, &next_label, bounds.as_ref()).map_err(|e| e.to_string())?;
            Ok(())
        }
    }
}

pub async fn open_file_dialog_from_menu(
    app: AppHandle,
    parent: Option<WebviewWindow>,
) -> Result<bool, String> {
    let mut builder = app.dialog().file().add_filter("H5P Package", &["h5p"]);
    if let Some(ref win) = parent {
        builder = builder.set_parent(win);
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    builder.pick_file(move |picked| {
        let _ = tx.send(picked);
    });
    let picked = rx
        .await
        .map_err(|_| "Open file dialog closed unexpectedly".to_string())?;
    let Some(file_path) = picked else {
        return Ok(false);
    };
    let path = file_path
        .into_path()
        .map_err(|e| format!("Selected file is not a local path: {e}"))?;
    let asking = parent.as_ref().map(|w| w.label());
    let lib_set = app.state::<StudioState>().current_library_set();
    open_path_in_app(&app, asking, path, lib_set).await?;
    Ok(true)
}

#[tauri::command]
pub async fn new_document(app: AppHandle, state: State<'_, StudioState>) -> Result<(), String> {
    let label = state.next_window_label();
    let bounds = state.saved_window_bounds();
    spawn_document_window(&app, &label, bounds.as_ref()).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn open_document_dialog(app: AppHandle, window: WebviewWindow) -> Result<bool, String> {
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
        return Ok(false);
    };
    let path = file_path
        .into_path()
        .map_err(|e| format!("Selected file is not a local path: {e}"))?;
    open_path_in_app(&app, Some(window.label()), path, LibrarySet::V128).await?;
    Ok(true)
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
    state.save_window_bounds_from(&window);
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
            let _ = app.emit_to(&next, "close-requested", ());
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
    window: WebviewWindow,
    state: State<'_, StudioState>,
    payload: SavePayload,
) -> Result<DocumentSummary, String> {
    let session_id = state.session_id_for_window(window.label())?;
    let workspace = state.workspace.clone();
    tauri::async_runtime::spawn_blocking(move || workspace.apply_editor_state(&session_id, payload))
        .await
        .map_err(|e| format!("Failed to join preview task: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_document(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
    payload: SavePayload,
) -> Result<DocumentSummary, String> {
    let session_id = state.session_id_for_window(window.label())?;
    let summary = state
        .workspace
        .save_session(&session_id, payload, None)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(src) = &summary.source_path {
        state.record_recent_and_refresh_menu(&app, Path::new(src));
    }
    Ok(summary)
}

#[tauri::command]
pub async fn save_document_as_dialog(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
    payload: SavePayload,
    suggested_name: Option<String>,
) -> Result<Option<DocumentSummary>, String> {
    let session_id = state.session_id_for_window(window.label())?;
    let mut dialog = app
        .dialog()
        .file()
        .set_parent(&window)
        .add_filter("H5P Package", &["h5p"]);
    if let Some(name) = suggested_name {
        dialog = dialog.set_file_name(format!("{}.h5p", sanitize_export_stem(&name)));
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
        .save_session(&session_id, payload, Some(path.clone()))
        .await
        .map_err(|e| e.to_string())?;
    state.record_recent_and_refresh_menu(&app, &path);
    Ok(Some(summary))
}

#[tauri::command]
pub fn set_dirty(
    window: WebviewWindow,
    state: State<'_, StudioState>,
    dirty: bool,
) -> Result<(), String> {
    let session_id = state.session_id_for_window(window.label())?;
    state
        .workspace
        .set_dirty(&session_id, dirty)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reset_learner_state(
    window: WebviewWindow,
    state: State<'_, StudioState>,
) -> Result<(), String> {
    let session_id = state.session_id_for_window(window.label())?;
    state
        .workspace
        .reset_user_data(&session_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_recoverable(state: State<'_, StudioState>) -> Vec<RecoverableSession> {
    if state.recovery_offered.swap(true, Ordering::SeqCst) {
        return Vec::new();
    }
    state.recoverable.lock().unwrap().clone()
}

#[tauri::command]
pub async fn confirm_recover(
    app: AppHandle,
    window: WebviewWindow,
    title: String,
    source_path: Option<String>,
) -> Result<bool, String> {
    let subtitle = match source_path {
        Some(p) => format!("\"{title}\"\n({p})"),
        None => format!("\"{title}\""),
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .message(format!(
            "H5P Studio found unsaved changes from a previous session for {subtitle}.\n\nWould you like to recover this document?"
        ))
        .title("Recover Unsaved Document")
        .kind(MessageDialogKind::Warning)
        .parent(&window)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Recover".into(),
            "Discard".into(),
        ))
        .show_with_result(move |res| {
            let _ = tx.send(res);
        });
    let res = rx
        .await
        .map_err(|_| "Recovery dialog closed unexpectedly".to_string())?;
    let recover = matches!(res, MessageDialogResult::Ok | MessageDialogResult::Yes)
        || matches!(&res, MessageDialogResult::Custom(s) if s == "Recover");
    Ok(recover)
}

#[tauri::command]
pub async fn recover_document(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
    id: String,
) -> Result<Option<DocumentSummary>, String> {
    let workspace = state.workspace.clone();
    let rec_id = id.clone();
    let doc = tauri::async_runtime::spawn_blocking(move || workspace.recover_session(&rec_id))
        .await
        .map_err(|e| format!("Failed to join recovery task: {e}"))?
        .map_err(|e| e.to_string())?;
    state.recoverable.lock().unwrap().retain(|r| r.id != id);

    let label = window.label().to_string();
    let can_reuse = state
        .window_sessions
        .lock()
        .unwrap()
        .get(&label)
        .and_then(|sid| state.workspace.session_summary(sid).ok())
        .is_some_and(|s| s.source_path.is_none() && !s.dirty && s.main_library.is_none());

    if can_reuse {
        let prev = state
            .window_sessions
            .lock()
            .unwrap()
            .insert(label, doc.session_id.clone());
        if let Some(prev_id) = prev {
            let _ = state.workspace.close_session(&prev_id).await;
        }
        Ok(Some(doc))
    } else {
        let next_label = state.next_window_label();
        state
            .window_sessions
            .lock()
            .unwrap()
            .insert(next_label.clone(), doc.session_id.clone());
        let bounds = state.saved_window_bounds();
        spawn_document_window(&app, &next_label, bounds.as_ref()).map_err(|e| e.to_string())?;
        Ok(None)
    }
}

#[tauri::command]
pub fn discard_recoverable(state: State<'_, StudioState>, id: String) -> Result<(), String> {
    state.recoverable.lock().unwrap().retain(|r| r.id != id);
    state
        .workspace
        .discard_recoverable(&id)
        .map_err(|e| e.to_string())
}

pub fn validate_external_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        && !trimmed.chars().any(|c| c.is_control())
    {
        Ok(trimmed)
    } else {
        Err(format!("Refused non-HTTP(S) external URL: {trimmed}"))
    }
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    let safe_url = validate_external_url(&url)?;
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .arg(safe_url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", safe_url])
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(safe_url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
    }
    Ok(())
}

/// Room for an extension within the 255 bytes most file systems allow for a name.
const MAX_STEM_BYTES: usize = 150;

/// A file or folder name made from a document title, without extension. Letters of any script
/// stay; only what Windows, macOS or Linux refuse in a name is replaced.
fn sanitize_export_stem(raw: &str) -> String {
    let mut name = raw.trim();
    let end = name.len().saturating_sub(4);
    if name
        .get(end..)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(".h5p"))
    {
        name = &name[..end];
    }
    let mut cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // A leading dot hides the file; Windows drops trailing dots and spaces.
    let edge = |c: char| c == '.' || c.is_whitespace();
    cleaned = cleaned.trim_matches(edge).to_string();
    if is_windows_device_name(&cleaned) {
        cleaned.insert(0, '_');
    }
    let mut len = cleaned.len().min(MAX_STEM_BYTES);
    while !cleaned.is_char_boundary(len) {
        len -= 1;
    }
    cleaned.truncate(len);
    let cleaned = cleaned.trim_end_matches(edge);
    if cleaned.is_empty() {
        "h5p-export".to_string()
    } else {
        cleaned.to_string()
    }
}

/// True for the names Windows reserves for devices, with or without an extension.
fn is_windows_device_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name).trim_end();
    let upper = base.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || upper
            .strip_prefix("COM")
            .or_else(|| upper.strip_prefix("LPT"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
}

#[tauri::command]
pub async fn export_document_dialog(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
    format: String,
    payload: SavePayload,
    options: h5p_export::ExportOptions,
    suggested_name: Option<String>,
) -> Result<Option<h5p_export::ExportSummary>, String> {
    let session_id = state.session_id_for_window(window.label())?;
    let stem = sanitize_export_stem(suggested_name.as_deref().unwrap_or("h5p-export"));

    // Sync latest editor params and promote any #tmp uploads before exporting
    let ws_sync = state.workspace.clone();
    let sid_sync = session_id.clone();
    tauri::async_runtime::spawn_blocking(move || ws_sync.apply_editor_state(&sid_sync, payload))
        .await
        .map_err(|e| format!("Failed to join pre-export sync task: {e}"))?
        .map_err(|e| e.to_string())?;

    match format.as_str() {
        "scorm" => {
            let Some(path) = pick_zip_target(&app, &window, "SCORM 1.2 Package", &stem).await?
            else {
                return Ok(None);
            };
            let ws = state.workspace.clone();
            let summary = tauri::async_runtime::spawn_blocking(move || {
                h5p_export::export_session_scorm12(&ws, &session_id, &path, &options)
            })
            .await
            .map_err(|e| format!("Failed to join SCORM export task: {e}"))?
            .map_err(|e| e.to_string())?;
            Ok(Some(summary))
        }
        "html" => {
            let (tx, rx) = tokio::sync::oneshot::channel();
            app.dialog()
                .file()
                .set_parent(&window)
                .set_title("Choose Destination Folder for Standalone HTML Export")
                .pick_folder(move |picked| {
                    let _ = tx.send(picked);
                });
            let picked = rx
                .await
                .map_err(|_| "Export dialog closed unexpectedly".to_string())?;
            let Some(folder_path) = picked else {
                return Ok(None);
            };
            let parent_dir = folder_path
                .into_path()
                .map_err(|e| format!("Selected folder is not a local path: {e}"))?;
            let out_dir = parent_dir.join(&stem);
            let ws = state.workspace.clone();
            let summary = tauri::async_runtime::spawn_blocking(move || {
                h5p_export::export_session_html(&ws, &session_id, &out_dir, &options)
            })
            .await
            .map_err(|e| format!("Failed to join HTML export task: {e}"))?
            .map_err(|e| e.to_string())?;
            Ok(Some(summary))
        }
        "htmlzip" => {
            let Some(path) = pick_zip_target(&app, &window, "Standalone HTML (ZIP)", &stem).await?
            else {
                return Ok(None);
            };
            let ws = state.workspace.clone();
            let summary = tauri::async_runtime::spawn_blocking(move || {
                h5p_export::export_session_html_zip(&ws, &session_id, &path, &options)
            })
            .await
            .map_err(|e| format!("Failed to join HTML ZIP export task: {e}"))?
            .map_err(|e| e.to_string())?;
            Ok(Some(summary))
        }
        other => Err(format!("Unsupported export format: {other}")),
    }
}

/// Shows a save dialog for a `.zip` export target. `Ok(None)` means the user canceled.
async fn pick_zip_target(
    app: &AppHandle,
    window: &WebviewWindow,
    filter_name: &str,
    stem: &str,
) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_parent(window)
        .add_filter(filter_name, &["zip"])
        .set_file_name(format!("{stem}.zip"))
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let picked = rx
        .await
        .map_err(|_| "Export dialog closed unexpectedly".to_string())?;
    let Some(file_path) = picked else {
        return Ok(None);
    };
    let mut path = file_path
        .into_path()
        .map_err(|e| format!("Selected export target is not a local path: {e}"))?;
    if !has_zip_extension(&path) {
        let mut name = path.into_os_string();
        name.push(".zip");
        path = PathBuf::from(name);
    }
    Ok(Some(path))
}

/// True when the path already ends in `.zip` (case-insensitive). A name like `Lesson 1.2`
/// has the extension `2`, so it still needs `.zip` appended.
fn has_zip_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

#[tauri::command]
pub fn check_session_library_updates(
    window: WebviewWindow,
    state: State<'_, StudioState>,
) -> Result<Vec<LibraryCandidate>, String> {
    let session_id = state.session_id_for_window(window.label())?;
    state
        .workspace
        .inspect_session_library_updates(&session_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn confirm_install_libraries(
    app: AppHandle,
    window: WebviewWindow,
    candidates: Vec<LibraryCandidate>,
) -> Result<bool, String> {
    let mut lines: Vec<String> = candidates
        .iter()
        .take(8)
        .map(|c| match c.existing_patch_version {
            Some(old) => format!(
                "• {} {}.{}.{} (update from {}.{}.{})",
                c.title,
                c.major_version,
                c.minor_version,
                c.patch_version,
                c.major_version,
                c.minor_version,
                old
            ),
            None => format!(
                "• {} {}.{}.{} (new)",
                c.title, c.major_version, c.minor_version, c.patch_version
            ),
        })
        .collect();
    if candidates.len() > 8 {
        lines.push(format!("• … and {} more", candidates.len() - 8));
    }
    let msg = format!(
        "This H5P file contains {} new or updated {}:\n\n{}\n\nDo you want to install them into your local H5P Studio library store?",
        candidates.len(),
        if candidates.len() == 1 { "library" } else { "libraries" },
        lines.join("\n")
    );

    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .message(msg)
        .title("Install / Update Libraries")
        .kind(MessageDialogKind::Info)
        .parent(&window)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Install".into(),
            "Keep in Document Only".into(),
        ))
        .show_with_result(move |res| {
            let _ = tx.send(res);
        });
    let res = rx
        .await
        .map_err(|_| "Library install dialog closed unexpectedly".to_string())?;
    let install = matches!(res, MessageDialogResult::Ok | MessageDialogResult::Yes)
        || matches!(&res, MessageDialogResult::Custom(s) if s == "Install");
    Ok(install)
}

#[tauri::command]
pub async fn install_session_libraries(
    window: WebviewWindow,
    state: State<'_, StudioState>,
) -> Result<usize, String> {
    let session_id = state.session_id_for_window(window.label())?;
    let workspace = state.workspace.clone();
    let installed = tauri::async_runtime::spawn_blocking(move || {
        workspace.install_session_embedded_libraries(&session_id)
    })
    .await
    .map_err(|e| format!("Failed to join library install task: {e}"))?
    .map_err(|e| e.to_string())?;
    Ok(installed.len())
}

#[tauri::command]
pub fn list_installed_libraries(state: State<'_, StudioState>) -> Vec<InstalledLibraryInfo> {
    state.workspace.list_installed_libraries()
}

#[tauri::command]
pub async fn add_libraries_from_dialog(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
) -> Result<Option<usize>, String> {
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
        .map_err(|_| "Library picker dialog closed unexpectedly".to_string())?;
    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path = file_path
        .into_path()
        .map_err(|e| format!("Selected file is not a local path: {e}"))?;
    let workspace = state.workspace.clone();
    let installed = tauri::async_runtime::spawn_blocking(move || {
        workspace.install_libraries_from_h5p_file(&path)
    })
    .await
    .map_err(|e| format!("Failed to join library import task: {e}"))?
    .map_err(|e| e.to_string())?;
    Ok(Some(installed.len()))
}

#[tauri::command]
pub async fn delete_installed_library(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioState>,
    folder_name: String,
) -> Result<bool, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .message(format!(
            "Remove user-installed library \"{folder_name}\" from H5P Studio?\n\nIf a bundled version exists, H5P Studio will fall back to the bundled version."
        ))
        .title("Delete Library")
        .kind(MessageDialogKind::Warning)
        .parent(&window)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Delete".into(),
            "Cancel".into(),
        ))
        .show_with_result(move |res| {
            let _ = tx.send(res);
        });
    let res = rx
        .await
        .map_err(|_| "Delete confirmation closed unexpectedly".to_string())?;
    let confirmed = matches!(res, MessageDialogResult::Ok | MessageDialogResult::Yes)
        || matches!(&res, MessageDialogResult::Custom(s) if s == "Delete");
    if !confirmed {
        return Ok(false);
    }
    let workspace = state.workspace.clone();
    tauri::async_runtime::spawn_blocking(move || workspace.delete_user_library(&folder_name))
        .await
        .map_err(|e| format!("Failed to join library delete task: {e}"))?
        .map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command]
pub async fn sync_hub_registry(state: State<'_, StudioState>) -> Result<usize, String> {
    let (uuid, count) = state
        .workspace
        .refresh_hub_registry()
        .await
        .map_err(|e| e.to_string())?;
    {
        let mut s = state.settings.lock().unwrap();
        if !uuid.is_empty() && s.hub_site_uuid != uuid {
            s.hub_site_uuid = uuid;
            let _ = s.save_atomic(&state.settings_path);
        }
    }
    Ok(count)
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    window: WebviewWindow,
    interactive: bool,
) -> Result<String, String> {
    let current_ver = app.package_info().version.to_string();
    let updater = match app.updater() {
        Ok(u) => u,
        Err(e) => {
            if interactive {
                return Err(format!("Updater unavailable: {e}"));
            }
            return Ok("unavailable".into());
        }
    };

    let update = match updater.check().await {
        Ok(Some(u)) => u,
        Ok(None) => {
            if interactive {
                let (tx, rx) = tokio::sync::oneshot::channel();
                app.dialog()
                    .message(format!("H5P Studio v{current_ver} is up to date."))
                    .title("No Updates Available")
                    .kind(MessageDialogKind::Info)
                    .parent(&window)
                    .buttons(MessageDialogButtons::Ok)
                    .show_with_result(move |_| {
                        let _ = tx.send(());
                    });
                let _ = rx.await;
            }
            return Ok("up-to-date".into());
        }
        Err(e) => {
            tracing::info!("Update check skipped or failed: {e}");
            if interactive {
                return Err(format!("Could not check for updates: {e}"));
            }
            return Ok("offline".into());
        }
    };

    let next_ver = update.version.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .message(format!(
            "H5P Studio v{next_ver} is available (currently installed: v{current_ver}).\n\nDownload and install the update now? H5P Studio will restart automatically."
        ))
        .title("Update Available")
        .kind(MessageDialogKind::Info)
        .parent(&window)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Update & Restart".into(),
            "Later".into(),
        ))
        .show_with_result(move |res| {
            let _ = tx.send(res);
        });
    let res = rx
        .await
        .map_err(|_| "Update prompt closed unexpectedly".to_string())?;
    let confirmed = matches!(res, MessageDialogResult::Ok | MessageDialogResult::Yes)
        || matches!(&res, MessageDialogResult::Custom(s) if s == "Update & Restart");
    if !confirmed {
        return Ok("deferred".into());
    }

    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("Failed to install update v{next_ver}: {e}"))?;
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;
    use h5p_core::{CoreAssetManifest, H5pAssetPaths};

    #[test]
    fn zip_extension_is_appended_unless_already_present() {
        assert!(has_zip_extension(Path::new("/x/a.zip")));
        assert!(has_zip_extension(Path::new("/x/a.ZIP")));
        assert!(has_zip_extension(Path::new("a.Zip")));
        assert!(!has_zip_extension(Path::new("/x/Lesson 1.2")));
        assert!(!has_zip_extension(Path::new("/x/lesson")));
        assert!(!has_zip_extension(Path::new("/x/lesson.zip.bak")));
        assert!(!has_zip_extension(Path::new("/x/.zip")));
    }

    fn test_workspace() -> WorkspaceManager {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../h5p-core/tests/data");
        let paths = H5pAssetPaths {
            core_dir: root.join("core"),
            editor_dir: root.join("editor"),
            classic_libraries_dir: root.join("libraries"),
            v128_libraries_dir: Some(root.join("libraries-v128")),
            user_libraries_dir: None,
            mathjax_dir: None,
        };
        let manifest = CoreAssetManifest::embedded_v128().unwrap();
        WorkspaceManager::new(paths, manifest).unwrap()
    }

    #[test]
    fn bootstrap_for_window_returns_same_session_on_second_call() {
        let ws = test_workspace();
        let sessions = Mutex::new(HashMap::new());
        let initial_map = Mutex::new(HashMap::new());
        let pending = Mutex::new(VecDeque::new());

        let first = StudioState::get_or_create_window_session(
            &ws,
            &sessions,
            &initial_map,
            &pending,
            "main",
        )
        .expect("first bootstrap");
        let second = StudioState::get_or_create_window_session(
            &ws,
            &sessions,
            &initial_map,
            &pending,
            "main",
        )
        .expect("second bootstrap");
        assert_eq!(first.document.session_id, second.document.session_id);
        assert!(first.queued.is_empty());
        assert!(second.queued.is_empty());
    }

    #[tokio::test]
    async fn cold_start_queue_with_two_files_opens_two_distinct_documents() {
        let ws = test_workspace();
        let tmp = tempfile::tempdir().unwrap();
        let p1 = tmp.path().join("first.h5p");
        let p2 = tmp.path().join("second.h5p");

        for (path, title) in [(&p1, "First Doc"), (&p2, "Second Doc")] {
            let d = ws.create_new(LibrarySet::V128).unwrap();
            ws.save_session(
                &d.session_id,
                SavePayload {
                    main_library: "Test.Main 1.1".into(),
                    params: serde_json::json!({ "text": title }),
                    metadata: serde_json::json!({ "title": title }),
                },
                Some(path.clone()),
            )
            .await
            .unwrap();
            ws.close_session(&d.session_id).await.unwrap();
        }

        let sessions = Mutex::new(HashMap::new());
        let initial_map = Mutex::new(HashMap::new());
        let pending = Mutex::new(VecDeque::from(vec![p1.clone(), p2.clone()]));

        let main = StudioState::get_or_create_window_session(
            &ws,
            &sessions,
            &initial_map,
            &pending,
            "main",
        )
        .unwrap();
        assert_eq!(main.document.title, "First Doc");
        assert_eq!(main.queued, vec![p2.clone()]);

        initial_map
            .lock()
            .unwrap()
            .insert("doc-1".into(), main.queued[0].clone());
        let second = StudioState::get_or_create_window_session(
            &ws,
            &sessions,
            &initial_map,
            &pending,
            "doc-1",
        )
        .unwrap();
        assert_eq!(second.document.title, "Second Doc");
        assert!(second.queued.is_empty());
        assert_ne!(main.document.session_id, second.document.session_id);
    }

    #[test]
    fn export_stem_keeps_letters_of_any_script() {
        for name in [
            "Übungsblatt",
            "Übung Nr. 2 (neu)",
            "Ελληνικά",
            "日本語 レッスン",
            "a+b & c#1",
        ] {
            assert_eq!(sanitize_export_stem(name), name);
        }
        assert_eq!(sanitize_export_stem(" Quiz.h5p "), "Quiz");
        assert_eq!(sanitize_export_stem("Quiz.H5P"), "Quiz");
    }

    #[test]
    fn export_stem_replaces_what_file_systems_refuse() {
        assert_eq!(
            sanitize_export_stem("a/b\\c:d*e?f\"g<h>i|j\tk\u{0}l"),
            "a_b_c_d_e_f_g_h_i_j_k_l"
        );
        assert_eq!(sanitize_export_stem("Ende. . "), "Ende");
        assert_eq!(sanitize_export_stem(".hidden"), "hidden");
        for empty in ["", "   ", "..", ".h5p"] {
            assert_eq!(sanitize_export_stem(empty), "h5p-export", "{empty:?}");
        }
    }

    #[test]
    fn export_stem_avoids_windows_device_names() {
        for name in [
            "CON",
            "con",
            "Nul",
            "COM1",
            "lpt9",
            "AUX.backup",
            "PRN .x",
            "COM¹",
        ] {
            assert_eq!(sanitize_export_stem(name), format!("_{name}"));
        }
        for name in ["CONSOLE", "COM10", "Con brio"] {
            assert_eq!(sanitize_export_stem(name), name);
        }
    }

    #[test]
    fn export_stem_is_limited_in_bytes_on_a_char_boundary() {
        let long = sanitize_export_stem(&"ü".repeat(300));
        assert_eq!(long, "ü".repeat(MAX_STEM_BYTES / 2));
        let odd = sanitize_export_stem(&format!("a{}", "€".repeat(100)));
        assert!(odd.len() <= MAX_STEM_BYTES && odd.starts_with("a€"));
        let dot = format!("{} .tail", "a".repeat(MAX_STEM_BYTES - 2));
        assert_eq!(sanitize_export_stem(&dot), "a".repeat(MAX_STEM_BYTES - 2));
    }

    #[tokio::test]
    async fn a_damaged_start_file_gives_a_new_document_and_the_reason() {
        let ws = test_workspace();
        let tmp = tempfile::tempdir().unwrap();
        let broken = tmp.path().join("broken.h5p");
        std::fs::write(&broken, b"not a zip").unwrap();
        let queued = tmp.path().join("queued.h5p");
        std::fs::write(&queued, b"not a zip either").unwrap();

        let sessions = Mutex::new(HashMap::new());
        let initial_map = Mutex::new(HashMap::new());
        let pending = Mutex::new(VecDeque::from(vec![broken, queued.clone()]));

        let start = StudioState::get_or_create_window_session(
            &ws,
            &sessions,
            &initial_map,
            &pending,
            "main",
        )
        .expect("the window starts anyway");
        assert_eq!(start.document.source_path, None, "not a recent file");
        assert_eq!(start.document.main_library, None);
        assert!(!start.document.dirty);
        let error = start.open_error.expect("the reason");
        assert!(error.contains("broken.h5p"), "{error}");
        assert_eq!(start.queued, vec![queued]);
        assert_eq!(
            sessions.lock().unwrap().get("main"),
            Some(&start.document.session_id)
        );

        // A file opened afterwards takes the place of the empty document.
        let infos = vec![window_info("main".into(), start.document)];
        let good = tmp.path().join("good.h5p");
        assert_eq!(
            crate::windows::choose_open_target(&infos, Some("main"), &good),
            OpenTarget::Reuse("main".into())
        );
        let other = ws.create_new(LibrarySet::V128).unwrap();
        ws.save_session(
            &other.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: serde_json::json!({}),
                metadata: serde_json::json!({ "title": "Good" }),
            },
            Some(good.clone()),
        )
        .await
        .unwrap();
        assert_eq!(ws.open_h5p(&good, LibrarySet::V128).unwrap().title, "Good");
    }

    #[test]
    fn external_url_validation_allows_only_http_and_https() {
        assert!(validate_external_url("https://h5p.org/documentation").is_ok());
        assert!(validate_external_url("http://example.com/a?b=1").is_ok());
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("https://example.com/\nfoo").is_err());
    }
}
