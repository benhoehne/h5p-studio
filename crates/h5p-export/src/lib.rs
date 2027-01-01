mod archive;
pub mod brand;
pub mod bundle;
pub mod css;
mod formulas;
mod inline;
mod later_files;
mod licenses;
mod remote_fonts;
pub mod scorm;

pub use scorm::{export_scorm12, export_session_scorm12};

use crate::archive::write_zip_atomic;
use crate::bundle::{build_export_bundle, TemplateKind};
use h5p_core::libraries::InstalledLibrary;
use h5p_core::manifest::{CoreAssetManifest, H5pAssetPaths};
use h5p_core::types::{H5pJson, LibraryId};
use h5p_core::WorkspaceManager;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("H5P core error: {0}")]
    Core(#[from] h5p_core::H5pError),
    #[error("Invalid export option: {0}")]
    InvalidOption(String),
    #[error("Invalid H5P content: {0}")]
    InvalidContent(String),
    #[error("Missing required libraries: {0}")]
    MissingLibraries(String),
    #[error("Missing asset: {0}")]
    MissingAsset(String),
}

pub type Result<T> = std::result::Result<T, ExportError>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportOptions {
    pub mastery_score: u8,
    pub max_width: Option<u32>,
    pub restrict_width_and_center: bool,
    pub margin_x: u32,
    pub margin_y: u32,
    pub language: String,
    pub extra_css: Option<String>,
    pub brand_color: Option<String>,
    pub brand_font: Option<String>,
    pub show_rights: bool,
    pub show_embed: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            mastery_score: 75,
            max_width: Some(1200),
            restrict_width_and_center: true,
            margin_x: 0,
            margin_y: 20,
            language: "en".to_string(),
            extra_css: None,
            brand_color: None,
            brand_font: None,
            show_rights: false,
            show_embed: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSummary {
    pub output_path: String,
    pub media_files_count: usize,
    pub html_bytes: usize,
}

/// Exports a package (already extracted in `content_dir` with resolved `library_view`) to a
/// stand-alone HTML folder: `<output_dir>/index.html` + `<output_dir>/index/<media...>`.
#[allow(clippy::too_many_arguments)]
pub fn export_html_external(
    assets: &H5pAssetPaths,
    manifest: &CoreAssetManifest,
    h5p_json: &H5pJson,
    content_json: &Value,
    content_dir: &Path,
    library_view: &HashMap<LibraryId, InstalledLibrary>,
    output_dir: &Path,
    options: &ExportOptions,
) -> Result<ExportSummary> {
    let bundled = build_export_bundle(
        assets,
        manifest,
        h5p_json,
        content_json,
        content_dir,
        library_view,
        options,
        TemplateKind::HtmlExternal,
    )?;

    fs::create_dir_all(output_dir)?;
    let index_html = output_dir.join("index.html");
    let tmp_html = output_dir.join(".index.html.tmp");
    fs::write(&tmp_html, bundled.html.as_bytes())?;
    fs::rename(&tmp_html, &index_html)?;

    if !bundled.content_files.is_empty() {
        let media_root = output_dir.join("index");
        for rel in &bundled.content_files {
            let src = content_dir.join(rel);
            let dst = media_root.join(rel);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&src, &dst)?;
        }
    }

    Ok(ExportSummary {
        output_path: index_html.to_string_lossy().to_string(),
        media_files_count: bundled.content_files.len(),
        html_bytes: bundled.html.len(),
    })
}

/// Exports an active `WorkspaceManager` session to a stand-alone HTML folder.
pub fn export_session_html(
    workspace: &WorkspaceManager,
    session_id: &str,
    output_dir: &Path,
    options: &ExportOptions,
) -> Result<ExportSummary> {
    let session_arc = workspace.get_session(session_id)?;
    let (h5p_json, content_json, content_dir, library_view) = {
        let s = session_arc.read();
        (
            s.h5p_json.clone(),
            s.content_json.clone(),
            s.content_dir(),
            std::sync::Arc::clone(&s.library_view),
        )
    };
    export_html_external(
        &workspace.assets,
        &workspace.manifest,
        &h5p_json,
        &content_json,
        &content_dir,
        &library_view,
        output_dir,
        options,
    )
}

/// Exports a package to a stand-alone HTML ZIP archive with the same layout as the folder export
/// (`index.html` + `index/<media...>` at the archive root), written atomically.
#[allow(clippy::too_many_arguments)]
pub fn export_html_zip(
    assets: &H5pAssetPaths,
    manifest: &CoreAssetManifest,
    h5p_json: &H5pJson,
    content_json: &Value,
    content_dir: &Path,
    library_view: &HashMap<LibraryId, InstalledLibrary>,
    zip_path: &Path,
    options: &ExportOptions,
) -> Result<ExportSummary> {
    let bundled = build_export_bundle(
        assets,
        manifest,
        h5p_json,
        content_json,
        content_dir,
        library_view,
        options,
        TemplateKind::HtmlExternal,
    )?;

    write_zip_atomic(zip_path, |zip, opts| {
        zip.start_file("index.html", opts)?;
        zip.write_all(bundled.html.as_bytes())?;
        for rel in &bundled.content_files {
            let data = fs::read(content_dir.join(rel))?;
            zip.start_file(format!("index/{rel}"), opts)?;
            zip.write_all(&data)?;
        }
        Ok(())
    })?;

    Ok(ExportSummary {
        output_path: zip_path.to_string_lossy().to_string(),
        media_files_count: bundled.content_files.len(),
        html_bytes: bundled.html.len(),
    })
}

/// Exports an active `WorkspaceManager` session to a stand-alone HTML ZIP archive.
pub fn export_session_html_zip(
    workspace: &WorkspaceManager,
    session_id: &str,
    zip_path: &Path,
    options: &ExportOptions,
) -> Result<ExportSummary> {
    let session_arc = workspace.get_session(session_id)?;
    let (h5p_json, content_json, content_dir, library_view) = {
        let s = session_arc.read();
        (
            s.h5p_json.clone(),
            s.content_json.clone(),
            s.content_dir(),
            std::sync::Arc::clone(&s.library_view),
        )
    };
    export_html_zip(
        &workspace.assets,
        &workspace.manifest,
        &h5p_json,
        &content_json,
        &content_dir,
        &library_view,
        zip_path,
        options,
    )
}

/// Helper to read optional CSS file from disk.
pub fn read_css_file(path: &PathBuf) -> Result<String> {
    Ok(fs::read_to_string(path)?)
}
