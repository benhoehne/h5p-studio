use std::path::Path;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::AppHandle;

pub fn build_menu(app: &AppHandle, recent_files: &[String]) -> tauri::Result<Menu<tauri::Wry>> {
    let app_check_updates = MenuItem::with_id(
        app,
        "app_check_updates",
        "Check for Updates…",
        true,
        None::<&str>,
    )?;
    let app_settings =
        MenuItem::with_id(app, "app_settings", "Settings…", true, Some("CmdOrCtrl+,"))?;
    let app_quit = MenuItem::with_id(
        app,
        "app_quit",
        "Quit H5P Studio",
        true,
        Some("CmdOrCtrl+Q"),
    )?;
    #[cfg(target_os = "macos")]
    let app_menu = Submenu::with_items(
        app,
        "H5P Studio",
        true,
        &[
            &PredefinedMenuItem::about(app, None, None)?,
            &app_check_updates,
            &PredefinedMenuItem::separator(app)?,
            &app_settings,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::services(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &app_quit,
        ],
    )?;

    let file_new = MenuItem::with_id(app, "file_new", "New H5P", true, Some("CmdOrCtrl+N"))?;
    let file_open = MenuItem::with_id(app, "file_open", "Open…", true, Some("CmdOrCtrl+O"))?;

    let existing_recents: Vec<(usize, &String)> = recent_files
        .iter()
        .enumerate()
        .filter(|(_, p)| Path::new(p).is_file())
        .take(10)
        .collect();
    let recent_submenu = Submenu::new(app, "Open Recent", true)?;
    if existing_recents.is_empty() {
        let empty = MenuItem::with_id(app, "recent_empty", "No Recent Files", false, None::<&str>)?;
        recent_submenu.append(&empty)?;
    } else {
        for (idx, path_str) in existing_recents {
            let label = Path::new(path_str)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path_str.clone());
            let item = MenuItem::with_id(app, format!("recent_{idx}"), label, true, None::<&str>)?;
            recent_submenu.append(&item)?;
        }
        recent_submenu.append(&PredefinedMenuItem::separator(app)?)?;
        let clear = MenuItem::with_id(app, "recent_clear", "Clear Menu", true, None::<&str>)?;
        recent_submenu.append(&clear)?;
    }

    let file_save = MenuItem::with_id(app, "file_save", "Save", true, Some("CmdOrCtrl+S"))?;
    let file_save_as = MenuItem::with_id(
        app,
        "file_save_as",
        "Save As…",
        true,
        Some("CmdOrCtrl+Shift+S"),
    )?;
    let file_export_scorm = MenuItem::with_id(
        app,
        "file_export_scorm",
        "Export to SCORM 1.2…",
        true,
        Some("CmdOrCtrl+E"),
    )?;
    let file_export_html = MenuItem::with_id(
        app,
        "file_export_html",
        "Export to Standalone HTML…",
        true,
        Some("CmdOrCtrl+Shift+E"),
    )?;
    let file_export_htmlzip = MenuItem::with_id(
        app,
        "file_export_htmlzip",
        "Export to Standalone HTML (.zip)…",
        true,
        None::<&str>,
    )?;
    #[cfg(target_os = "macos")]
    let file_menu = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &file_new,
            &file_open,
            &recent_submenu,
            &PredefinedMenuItem::separator(app)?,
            &file_save,
            &file_save_as,
            &PredefinedMenuItem::separator(app)?,
            &file_export_scorm,
            &file_export_html,
            &file_export_htmlzip,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    #[cfg(not(target_os = "macos"))]
    let file_menu = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &file_new,
            &file_open,
            &recent_submenu,
            &PredefinedMenuItem::separator(app)?,
            &file_save,
            &file_save_as,
            &PredefinedMenuItem::separator(app)?,
            &file_export_scorm,
            &file_export_html,
            &file_export_htmlzip,
            &PredefinedMenuItem::separator(app)?,
            &app_settings,
            &app_check_updates,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
            &app_quit,
        ],
    )?;

    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;

    let view_edit = MenuItem::with_id(app, "view_edit", "Editor Only", true, Some("CmdOrCtrl+1"))?;
    let view_preview = MenuItem::with_id(
        app,
        "view_preview",
        "Preview Only",
        true,
        Some("CmdOrCtrl+2"),
    )?;
    let view_split = MenuItem::with_id(app, "view_split", "Split View", true, Some("CmdOrCtrl+3"))?;
    let view_menu =
        Submenu::with_items(app, "View", true, &[&view_edit, &view_preview, &view_split])?;

    let window_menu = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
        ],
    )?;

    #[cfg(target_os = "macos")]
    return Menu::with_items(
        app,
        &[&app_menu, &file_menu, &edit_menu, &view_menu, &window_menu],
    );
    #[cfg(not(target_os = "macos"))]
    return Menu::with_items(app, &[&file_menu, &edit_menu, &view_menu, &window_menu]);
}
