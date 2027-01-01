#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod menu;
mod question;
mod settings;
mod windows;

use commands::StudioState;
use h5p_core::{CoreAssetManifest, H5pAssetPaths, WorkspaceManager};
use settings::AppSettings;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{DragDropEvent, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// Where the app keeps its own files.
#[derive(Debug)]
struct AppFolders {
    libraries: PathBuf,
    workspaces: PathBuf,
    settings: PathBuf,
    hub_cache: PathBuf,
}

impl AppFolders {
    /// There is no substitute for the app data folder: files elsewhere would not be found again,
    /// and the clean-up at start deletes folders.
    fn new<E: std::fmt::Display>(app_data_dir: Result<PathBuf, E>) -> Result<Self, String> {
        let problem = match app_data_dir {
            Ok(dir) if dir.is_absolute() => {
                return Ok(Self {
                    libraries: dir.join("libraries"),
                    workspaces: dir.join("workspaces"),
                    settings: dir.join("settings.json"),
                    hub_cache: dir.join("hub-cache.json"),
                });
            }
            Ok(dir) => format!("`{}` is not a full path", dir.display()),
            Err(e) => e.to_string(),
        };
        Err(format!(
            "H5P Studio could not determine its data folder: {problem}"
        ))
    }
}

/// Shows why the app cannot start and ends it when the message is closed. `setup` must return
/// normally for that: a blocking dialog on the main thread would never appear.
fn quit_with_message(app: &tauri::App, message: String) {
    tracing::error!("{message}");
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    app.dialog()
        .message(message)
        .title("H5P Studio cannot start")
        .kind(MessageDialogKind::Error)
        .show(|_| std::process::exit(1));
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("h5p_core=info,h5p_studio_app=info")
        .init();

    let initial_files: VecDeque<PathBuf> = std::env::args()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("h5p"))
                && p.is_file()
        })
        .collect();
    let pending_open_files = Arc::new(Mutex::new(initial_files));
    let pending_for_si = pending_open_files.clone();
    let pending_for_setup = pending_open_files.clone();
    #[cfg(target_os = "macos")]
    let pending_for_run = pending_open_files.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(
            move |app, args, _cwd| {
                let paths: Vec<PathBuf> = args
                    .into_iter()
                    .skip(1)
                    .map(PathBuf::from)
                    .filter(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("h5p"))
                            && p.is_file()
                    })
                    .collect();
                if paths.is_empty() {
                    if let Some(win) = windows::focused_window(app) {
                        let _ = win.unminimize();
                        let _ = win.set_focus();
                    }
                } else if let Some(state) = app.try_state::<StudioState>() {
                    let h = app.clone();
                    let lib_set = state.current_library_set();
                    tauri::async_runtime::spawn(async move {
                        for p in paths {
                            let _ = commands::open_path_in_app(&h, None, p, lib_set).await;
                        }
                    });
                } else {
                    let mut q = pending_for_si.lock().unwrap();
                    for p in paths {
                        q.push_back(p);
                    }
                }
            },
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let mut extra_paths = Vec::new();
            if let Ok(res_dir) = app.path().resource_dir() {
                extra_paths.push(res_dir.join("assets/h5p"));
            }
            let folders = match AppFolders::new(app.path().app_data_dir()) {
                Ok(folders) => folders,
                Err(message) => {
                    quit_with_message(app, message);
                    return Ok(());
                }
            };
            let settings_path = folders.settings;

            let mut loaded_settings = AppSettings::load_or_default(&settings_path);
            let recents = loaded_settings.prune_missing_recents();
            let saved_bounds = loaded_settings.window_bounds.clone();

            if let (Some(main_win), Some(bounds)) =
                (app.get_webview_window("main"), saved_bounds.as_ref())
            {
                windows::apply_window_bounds(&main_win, bounds);
            }

            if let Err(e) = h5p_core::install::clean_up_interrupted_install(&folders.libraries) {
                tracing::warn!("Could not undo an interrupted library installation: {e}");
            }

            let asset_paths = H5pAssetPaths::discover(&extra_paths, Some(folders.libraries))
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e.to_string()))?;
            let manifest = CoreAssetManifest::embedded_v128()
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
            let workspace = Arc::new(
                WorkspaceManager::with_workspaces_root(asset_paths, manifest, folders.workspaces)
                    .map_err(|e| std::io::Error::other(e.to_string()))?,
            );

            if let Err(e) = workspace.set_hub_config(
                Some(&loaded_settings.hub_url),
                Some(loaded_settings.hub_site_uuid.clone()),
            ) {
                tracing::warn!("Invalid hub_url in settings.json (falling back to offline): {e}");
            }
            workspace.set_hub_cache_path(folders.hub_cache);

            let recoverable = workspace.scan_and_prune_recoverable().unwrap_or_else(|e| {
                tracing::warn!("Failed scanning recoverable workspaces: {e}");
                Vec::new()
            });
            if !recoverable.is_empty() {
                tracing::info!(
                    count = recoverable.len(),
                    "Found crashed dirty documents for recovery"
                );
            }

            let server = tauri::async_runtime::block_on(h5p_core::start_server(workspace.clone()))
                .map_err(|e| std::io::Error::other(e.to_string()))?;

            tracing::info!("Embedded H5P server listening on {}", server.base_url);

            app.manage(StudioState {
                workspace: workspace.clone(),
                server,
                pending_open_files: pending_for_setup,
                window_initial_files: Arc::new(Mutex::new(HashMap::new())),
                window_sessions: Arc::new(Mutex::new(HashMap::new())),
                closing_windows: Mutex::new(HashSet::new()),
                window_counter: AtomicUsize::new(1),
                quitting: AtomicBool::new(false),
                recoverable: Mutex::new(recoverable),
                recovery_offered: AtomicBool::new(false),
                settings_path,
                settings: Mutex::new(loaded_settings),
            });

            let handle_ask = app.handle().clone();
            workspace.set_install_approver(Arc::new(move |request| {
                Box::pin(commands::ask_install(handle_ask.clone(), request))
            }));

            // Non-blocking background Hub catalog sync on startup when cache is missing or stale (offline-safe).
            if workspace.hub_config().base_url.is_some() && !workspace.hub_cache_is_fresh() {
                let handle_bg = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = handle_bg.try_state::<StudioState>() {
                        match state.workspace.refresh_hub_registry().await {
                            Ok((uuid, count)) => {
                                tracing::info!(count, "Synced Content Type Hub catalog");
                                let mut s = state.settings.lock().unwrap();
                                if s.hub_site_uuid != uuid && !uuid.is_empty() {
                                    s.hub_site_uuid = uuid;
                                    let _ = s.save_atomic(&state.settings_path);
                                }
                            }
                            Err(e) => {
                                tracing::info!(
                                    "Content Type Hub sync skipped (offline or unreachable): {e}"
                                );
                            }
                        }
                    }
                });
            }

            let app_menu = menu::build_menu(app.handle(), &recents)?;
            app.set_menu(app_menu)?;
            app.on_menu_event(|handle, event| {
                let id = event.id().as_ref();
                match id {
                    "app_quit" => {
                        let state = handle.state::<StudioState>();
                        let first_label =
                            state.window_sessions.lock().unwrap().keys().next().cloned();
                        if let Some(label) = first_label {
                            state.quitting.store(true, Ordering::SeqCst);
                            let _ = handle.emit_to(&label, "close-requested", ());
                        } else {
                            handle.exit(0);
                        }
                    }
                    "file_new" => {
                        let state = handle.state::<StudioState>();
                        let label = state.next_window_label();
                        let bounds = state.saved_window_bounds();
                        let _ = windows::spawn_document_window(handle, &label, bounds.as_ref());
                    }
                    "file_open" => {
                        let h = handle.clone();
                        let focused = windows::focused_window(handle);
                        tauri::async_runtime::spawn(async move {
                            let _ = commands::open_file_dialog_from_menu(h, focused).await;
                        });
                    }
                    "recent_clear" => {
                        let state = handle.state::<StudioState>();
                        state.clear_recent_files(handle);
                    }
                    other if other.starts_with("recent_") => {
                        if let Ok(idx) = other["recent_".len()..].parse::<usize>() {
                            let state = handle.state::<StudioState>();
                            let maybe_path = state
                                .settings
                                .lock()
                                .unwrap()
                                .recent_files
                                .get(idx)
                                .cloned();
                            if let Some(path_str) = maybe_path {
                                let h = handle.clone();
                                let asking =
                                    windows::focused_window(handle).map(|w| w.label().to_string());
                                let lib_set = state.current_library_set();
                                tauri::async_runtime::spawn(async move {
                                    let _ = commands::open_path_in_app(
                                        &h,
                                        asking.as_deref(),
                                        PathBuf::from(path_str),
                                        lib_set,
                                    )
                                    .await;
                                });
                            }
                        }
                    }
                    _ => {
                        if let Some(win) = windows::focused_window(handle) {
                            let _ = handle.emit_to(win.label(), "menu-action", id);
                        }
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                let Some(state) = window.try_state::<StudioState>() else {
                    return;
                };
                if let Some(win) = window.app_handle().get_webview_window(window.label()) {
                    state.save_window_bounds_from(&win);
                }
                let label = window.label();
                let already_closing = state.closing_windows.lock().unwrap().contains(label);
                let has_session = state.window_sessions.lock().unwrap().contains_key(label);
                if !already_closing && has_session {
                    api.prevent_close();
                    let _ = window.emit_to(window.label(), "close-requested", ());
                }
            }
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                let Some(state) = window.try_state::<StudioState>() else {
                    return;
                };
                let h5p_paths: Vec<PathBuf> = paths
                    .iter()
                    .filter(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("h5p"))
                            && p.is_file()
                    })
                    .cloned()
                    .collect();
                if !h5p_paths.is_empty() {
                    let h = window.app_handle().clone();
                    let asking = window.label().to_string();
                    let lib_set = state.current_library_set();
                    tauri::async_runtime::spawn(async move {
                        for p in h5p_paths {
                            let _ = commands::open_path_in_app(&h, Some(&asking), p, lib_set).await;
                        }
                    });
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap_app,
            commands::new_document,
            commands::open_document_dialog,
            commands::confirm_unsaved,
            commands::close_window,
            commands::cancel_quit,
            commands::apply_preview_state,
            commands::save_document,
            commands::save_document_as_dialog,
            commands::set_dirty,
            commands::reset_learner_state,
            commands::list_recoverable,
            commands::confirm_recover,
            commands::recover_document,
            commands::discard_recoverable,
            commands::update_settings,
            commands::open_external_url,
            commands::export_document_dialog,
            commands::offer_document_libraries,
            commands::list_installed_libraries,
            commands::add_libraries_from_dialog,
            commands::delete_installed_library,
            commands::sync_hub_registry,
            commands::check_for_updates,
        ])
        .build(tauri::generate_context!())
        .expect("Failed to build H5P Studio app");

    app.run(move |handle, event| match event {
        RunEvent::ExitRequested { api, .. } => {
            if let Some(state) = handle.try_state::<StudioState>() {
                let first_label = state.window_sessions.lock().unwrap().keys().next().cloned();
                if let Some(label) = first_label {
                    api.prevent_exit();
                    state.quitting.store(true, Ordering::SeqCst);
                    let _ = handle.emit_to(&label, "close-requested", ());
                }
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            let paths: Vec<PathBuf> = urls
                .into_iter()
                .filter_map(|u| u.to_file_path().ok())
                .collect();
            if paths.is_empty() {
                return;
            }
            if let Some(state) = handle.try_state::<StudioState>() {
                let has_ready_window = !state.window_sessions.lock().unwrap().is_empty();
                if !has_ready_window {
                    let mut q = pending_for_run.lock().unwrap();
                    for p in paths {
                        q.push_back(p);
                    }
                } else {
                    let h = handle.clone();
                    let lib_set = state.current_library_set();
                    tauri::async_runtime::spawn(async move {
                        for p in paths {
                            let _ = commands::open_path_in_app(&h, None, p, lib_set).await;
                        }
                    });
                }
            } else {
                // On macOS cold-start from Finder, application:openURLs: fires before setup()
                // finishes managing StudioState. Queue paths in the shared pending queue so
                // bootstrap_app picks them up immediately once setup() completes.
                let mut q = pending_for_run.lock().unwrap();
                for p in paths {
                    q.push_back(p);
                }
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_files_live_in_the_app_data_folder() {
        let base = std::env::temp_dir().join("app-data");
        let folders = AppFolders::new(Ok::<_, String>(base.clone())).unwrap();
        assert_eq!(folders.libraries, base.join("libraries"));
        assert_eq!(folders.workspaces, base.join("workspaces"));
        assert_eq!(folders.settings, base.join("settings.json"));
        assert_eq!(folders.hub_cache, base.join("hub-cache.json"));
    }

    #[test]
    fn without_an_app_data_folder_there_is_no_substitute() {
        let err = AppFolders::new(Err("no home directory")).unwrap_err();
        assert!(err.contains("data folder"), "{err}");
        assert!(err.contains("no home directory"), "{err}");
        assert!(AppFolders::new(Ok::<_, String>(PathBuf::new())).is_err());
        assert!(AppFolders::new(Ok::<_, String>(PathBuf::from("relative/dir"))).is_err());
    }
}
