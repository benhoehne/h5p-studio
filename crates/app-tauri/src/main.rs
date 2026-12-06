#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod menu;
mod windows;

use commands::StudioState;
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("h5p_core=info,h5p_studio_app=info")
        .init();

    let initial_files: VecDeque<PathBuf> = std::env::args()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("h5p") && p.is_file())
        .collect();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let mut extra_paths = Vec::new();
            if let Ok(res_dir) = app.path().resource_dir() {
                extra_paths.push(res_dir.join("assets/h5p"));
            }
            let user_libs = app.path().app_data_dir().ok().map(|d| d.join("libraries"));

            let asset_paths = H5pAssetPaths::discover(&extra_paths, user_libs)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e.to_string()))?;
            let manifest = CoreAssetManifest::embedded_v128()
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
            let workspace = Arc::new(
                WorkspaceManager::new(asset_paths, manifest)
                    .map_err(|e| std::io::Error::other(e.to_string()))?,
            );

            let server = tauri::async_runtime::block_on(h5p_core::start_server(workspace.clone()))
                .map_err(|e| std::io::Error::other(e.to_string()))?;

            tracing::info!("Embedded H5P server listening on {}", server.base_url);

            app.manage(StudioState {
                workspace,
                server,
                pending_open_files: Arc::new(Mutex::new(initial_files)),
                window_initial_files: Arc::new(Mutex::new(HashMap::new())),
                window_sessions: Arc::new(Mutex::new(HashMap::new())),
                closing_windows: Mutex::new(HashSet::new()),
                window_counter: AtomicUsize::new(1),
                quitting: AtomicBool::new(false),
            });

            let app_menu = menu::build_menu(app.handle())?;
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
                        let _ = windows::spawn_document_window(handle, &label);
                    }
                    "file_open" => {
                        let h = handle.clone();
                        let focused = windows::focused_window(handle);
                        tauri::async_runtime::spawn(async move {
                            let _ = commands::open_file_dialog_from_menu(h, focused).await;
                        });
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
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<StudioState>();
                let label = window.label();
                let already_closing = state.closing_windows.lock().unwrap().contains(label);
                let has_session = state.window_sessions.lock().unwrap().contains_key(label);
                if !already_closing && has_session {
                    api.prevent_close();
                    let _ = window.emit("close-requested", ());
                }
            }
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
            commands::switch_library_set,
            commands::set_dirty,
            commands::reset_learner_state,
        ])
        .build(tauri::generate_context!())
        .expect("Failed to build H5P Studio app");

    app.run(|handle, event| match event {
        RunEvent::ExitRequested { api, .. } => {
            let state = handle.state::<StudioState>();
            let first_label = state.window_sessions.lock().unwrap().keys().next().cloned();
            if let Some(label) = first_label {
                api.prevent_exit();
                state.quitting.store(true, Ordering::SeqCst);
                let _ = handle.emit_to(&label, "close-requested", ());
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
            let state = handle.state::<StudioState>();
            let has_ready_window = !state.window_sessions.lock().unwrap().is_empty();
            if !has_ready_window {
                let mut q = state.pending_open_files.lock().unwrap();
                for p in paths {
                    q.push_back(p);
                }
            } else {
                let h = handle.clone();
                tauri::async_runtime::spawn(async move {
                    for p in paths {
                        let _ = commands::open_path_in_app(&h, None, p, LibrarySet::V128).await;
                    }
                });
            }
        }
        _ => {}
    });
}
