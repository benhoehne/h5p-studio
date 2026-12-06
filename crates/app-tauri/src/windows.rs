use crate::settings::WindowBounds;
use std::path::{Path, PathBuf};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

#[derive(Debug, Clone)]
pub struct WindowDocInfo {
    pub label: String,
    pub source_path: Option<PathBuf>,
    pub dirty: bool,
    pub has_content_type: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenTarget {
    Focus(String),
    Reuse(String),
    NewWindow,
}

fn canonical_or_raw(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Pure, testable decision for where to open `target_path`:
/// 1. If the file is already open in any window (comparing canonical paths), focus that window.
/// 2. Else if the asking window (or, when opened from Finder, any open window) shows an untouched
///    blank new document (no source path, not dirty, no content type), reuse that window.
/// 3. Otherwise open a new document window.
pub fn choose_open_target(
    windows: &[WindowDocInfo],
    asking_label: Option<&str>,
    target_path: &Path,
) -> OpenTarget {
    let target_canon = canonical_or_raw(target_path);

    for win in windows {
        if let Some(src) = &win.source_path {
            if canonical_or_raw(src) == target_canon {
                return OpenTarget::Focus(win.label.clone());
            }
        }
    }

    if let Some(asker) = asking_label {
        if let Some(win) = windows.iter().find(|w| w.label == asker) {
            if win.source_path.is_none() && !win.dirty && !win.has_content_type {
                return OpenTarget::Reuse(win.label.clone());
            }
        }
        return OpenTarget::NewWindow;
    }

    if let Some(blank) = windows
        .iter()
        .find(|w| w.source_path.is_none() && !w.dirty && !w.has_content_type)
    {
        return OpenTarget::Reuse(blank.label.clone());
    }

    OpenTarget::NewWindow
}

pub fn spawn_document_window(
    app: &AppHandle,
    label: &str,
    bounds: Option<&WindowBounds>,
) -> tauri::Result<WebviewWindow> {
    let width = bounds.map(|b| b.width.max(1024.0)).unwrap_or(1440.0);
    let height = bounds.map(|b| b.height.max(680.0)).unwrap_or(920.0);
    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title("H5P Studio")
        .inner_size(width, height)
        .min_inner_size(1024.0, 680.0)
        .resizable(true);
    if let Some(b) = bounds {
        let offset = (app.webview_windows().len() as f64) * 24.0;
        builder = builder.position(b.x + offset, b.y + offset);
    }
    builder.build()
}

pub fn apply_window_bounds(window: &WebviewWindow, bounds: &WindowBounds) {
    let width = bounds.width.max(1024.0);
    let height = bounds.height.max(680.0);
    let _ = window.set_size(LogicalSize::new(width, height));
    let _ = window.set_position(LogicalPosition::new(bounds.x, bounds.y));
}

pub fn capture_window_bounds(window: &WebviewWindow) -> Option<WindowBounds> {
    let scale = window.scale_factor().unwrap_or(1.0);
    let size = window.inner_size().ok()?;
    let pos = window.outer_position().ok()?;
    Some(WindowBounds {
        width: (size.width as f64) / scale,
        height: (size.height as f64) / scale,
        x: (pos.x as f64) / scale,
        y: (pos.y as f64) / scale,
    })
}

pub fn focused_window(app: &AppHandle) -> Option<WebviewWindow> {
    let windows = app.webview_windows();
    windows
        .values()
        .find(|w| w.is_focused().unwrap_or(false))
        .or_else(|| windows.values().next())
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_open_target_focuses_already_open_canonical_path() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("lesson.h5p");
        std::fs::write(&file, b"zip").unwrap();
        let via_dot = tmp.path().join(".").join("lesson.h5p");

        let windows = vec![
            WindowDocInfo {
                label: "main".into(),
                source_path: None,
                dirty: false,
                has_content_type: false,
            },
            WindowDocInfo {
                label: "doc-1".into(),
                source_path: Some(file),
                dirty: true,
                has_content_type: true,
            },
        ];

        assert_eq!(
            choose_open_target(&windows, Some("main"), &via_dot),
            OpenTarget::Focus("doc-1".into())
        );
    }

    #[test]
    fn choose_open_target_reuses_untouched_blank_asking_window() {
        let windows = vec![WindowDocInfo {
            label: "main".into(),
            source_path: None,
            dirty: false,
            has_content_type: false,
        }];
        assert_eq!(
            choose_open_target(&windows, Some("main"), Path::new("/tmp/a.h5p")),
            OpenTarget::Reuse("main".into())
        );
    }

    #[test]
    fn choose_open_target_opens_new_window_when_asking_window_is_in_use() {
        let dirty_blank = vec![WindowDocInfo {
            label: "main".into(),
            source_path: None,
            dirty: true,
            has_content_type: false,
        }];
        assert_eq!(
            choose_open_target(&dirty_blank, Some("main"), Path::new("/tmp/a.h5p")),
            OpenTarget::NewWindow
        );

        let with_content_type = vec![WindowDocInfo {
            label: "main".into(),
            source_path: None,
            dirty: false,
            has_content_type: true,
        }];
        assert_eq!(
            choose_open_target(&with_content_type, Some("main"), Path::new("/tmp/a.h5p")),
            OpenTarget::NewWindow
        );

        let with_file = vec![WindowDocInfo {
            label: "main".into(),
            source_path: Some(PathBuf::from("/tmp/other.h5p")),
            dirty: false,
            has_content_type: true,
        }];
        assert_eq!(
            choose_open_target(&with_file, Some("main"), Path::new("/tmp/a.h5p")),
            OpenTarget::NewWindow
        );
    }
}
