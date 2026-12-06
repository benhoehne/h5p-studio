use crate::error::{H5pError, Result};
use crate::libraries::{InstalledLibrary, LibraryStore};
use crate::manifest::{CoreAssetManifest, H5pAssetPaths};
use crate::package::{
    copy_dir_recursive, extract_h5p_package, install_extracted_libraries,
    resolve_package_libraries, write_h5p_package_atomic,
};
use crate::types::{H5pJson, LibraryId, LibrarySet};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSummary {
    pub session_id: String,
    pub title: String,
    pub main_library: Option<String>,
    pub source_path: Option<String>,
    pub library_set: LibrarySet,
    pub dirty: bool,
    pub library_count: usize,
    pub has_v128: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePayload {
    pub main_library: String,
    pub params: Value,
    pub metadata: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserDataEntry {
    pub data: String,
    pub preload: bool,
}

pub struct DocumentSession {
    pub id: Uuid,
    pub work_dir: TempDir,
    pub source_path: Option<PathBuf>,
    pub library_set: LibrarySet,
    pub h5p_json: H5pJson,
    pub content_json: Value,
    pub embedded_libraries: HashMap<LibraryId, InstalledLibrary>,
    pub library_view: Arc<HashMap<LibraryId, InstalledLibrary>>,
    /// Keyed by `(sub_content_id, data_type)`. Kept strictly in memory for the session.
    pub user_data: HashMap<(String, String), UserDataEntry>,
    pub dirty: bool,
    pub save_lock: Arc<AsyncMutex<()>>,
}

impl DocumentSession {
    pub fn content_dir(&self) -> PathBuf {
        self.work_dir.path().join("content")
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.work_dir.path().join("tmp")
    }

    pub fn summary(&self, library_count: usize, has_v128: bool) -> DocumentSummary {
        DocumentSummary {
            session_id: self.id.to_string(),
            title: self.h5p_json.title.clone(),
            main_library: self.h5p_json.main_library_id().map(|id| id.ubername()),
            source_path: self
                .source_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            library_set: self.library_set,
            dirty: self.dirty,
            library_count,
            has_v128,
        }
    }
}

pub struct WorkspaceManager {
    pub assets: H5pAssetPaths,
    pub manifest: CoreAssetManifest,
    libraries: RwLock<Arc<LibraryStore>>,
    sessions: RwLock<HashMap<Uuid, Arc<RwLock<DocumentSession>>>>,
}

impl WorkspaceManager {
    pub fn new(assets: H5pAssetPaths, manifest: CoreAssetManifest) -> Result<Self> {
        let libraries = RwLock::new(Arc::new(LibraryStore::scan(&assets)?));
        Ok(Self {
            assets,
            manifest,
            libraries,
            sessions: RwLock::new(HashMap::new()),
        })
    }

    pub fn libraries(&self) -> Arc<LibraryStore> {
        Arc::clone(&self.libraries.read())
    }

    /// Rescans library layers (including the writable user overlay) and refreshes open sessions.
    pub fn rescan_libraries(&self) -> Result<()> {
        let fresh = Arc::new(LibraryStore::scan(&self.assets)?);
        *self.libraries.write() = Arc::clone(&fresh);
        let session_arcs: Vec<Arc<RwLock<DocumentSession>>> =
            self.sessions.read().values().cloned().collect();
        for arc in session_arcs {
            let mut s = arc.write();
            s.library_view = fresh.merged_view(s.library_set, Some(&s.embedded_libraries));
        }
        Ok(())
    }

    /// Extracts an uploaded `.h5p` package, validates and atomically installs any new/newer
    /// libraries into `user_libraries_dir`, copies uploaded media into the session's `content/`
    /// folder, rescans libraries, and returns `(h5p_json, content_json, installed_ids)`.
    pub fn install_uploaded_h5p(
        &self,
        session_id: &str,
        archive_path: &Path,
    ) -> Result<(H5pJson, Value, Vec<LibraryId>)> {
        let session_arc = self.get_session(session_id)?;
        let staging = tempfile::Builder::new()
            .prefix("h5p-upload-stage-")
            .tempdir()?;
        let extracted = extract_h5p_package(archive_path, staging.path())?;

        let installed_ids = if let Some(user_dir) = &self.assets.user_libraries_dir {
            let current_view = Arc::clone(&session_arc.read().library_view);
            install_extracted_libraries(
                &staging.path().join("embedded_libs"),
                user_dir,
                &current_view,
            )?
        } else {
            // Even without a configured user overlay, validate library folders cleanly
            let mut tmp_view = HashMap::new();
            for (id, lib) in &extracted.embedded_libraries {
                tmp_view.insert(id.clone(), lib.clone());
            }
            Vec::new()
        };

        // Copy uploaded media files (everything under content/ except content.json) into session content_dir
        let staged_content = staging.path().join("content");
        let target_content = session_arc.read().content_dir();
        if staged_content.is_dir() {
            fs::create_dir_all(&target_content)?;
            for entry_res in fs::read_dir(&staged_content)? {
                let entry = entry_res?;
                let name = entry.file_name();
                if name == "content.json" {
                    continue;
                }
                let src = entry.path();
                let dst = target_content.join(&name);
                if src.is_dir() {
                    copy_dir_recursive(&src, &dst)?;
                } else if src.is_file() {
                    fs::copy(&src, &dst)?;
                }
            }
        }

        if !installed_ids.is_empty() {
            self.rescan_libraries()?;
        }

        Ok((extracted.h5p_json, extracted.content_json, installed_ids))
    }

    pub fn create_new(&self, library_set: LibrarySet) -> Result<DocumentSummary> {
        let id = Uuid::new_v4();
        let work_dir = tempfile::Builder::new().prefix("h5p-studio-").tempdir()?;
        fs::create_dir_all(work_dir.path().join("content"))?;
        fs::create_dir_all(work_dir.path().join("tmp"))?;

        let libs = self.libraries();
        let library_view = libs.prepared_view(library_set);
        let session = DocumentSession {
            id,
            work_dir,
            source_path: None,
            library_set,
            h5p_json: H5pJson::default(),
            content_json: Value::Object(serde_json::Map::new()),
            embedded_libraries: HashMap::new(),
            library_view,
            user_data: HashMap::new(),
            dirty: false,
            save_lock: Arc::new(AsyncMutex::new(())),
        };
        let summary = session.summary(libs.count(library_set), libs.has_v128_overlay());
        self.sessions
            .write()
            .insert(id, Arc::new(RwLock::new(session)));
        Ok(summary)
    }

    pub fn open_h5p(&self, path: &Path, library_set: LibrarySet) -> Result<DocumentSummary> {
        let id = Uuid::new_v4();
        let work_dir = tempfile::Builder::new().prefix("h5p-studio-").tempdir()?;
        fs::create_dir_all(work_dir.path().join("tmp"))?;
        let extracted = extract_h5p_package(path, work_dir.path())?;
        let libs = self.libraries();
        let library_view = libs.merged_view(library_set, Some(&extracted.embedded_libraries));

        let session = DocumentSession {
            id,
            work_dir,
            source_path: Some(path.to_path_buf()),
            library_set,
            h5p_json: extracted.h5p_json,
            content_json: extracted.content_json,
            embedded_libraries: extracted.embedded_libraries,
            library_view,
            user_data: HashMap::new(),
            dirty: false,
            save_lock: Arc::new(AsyncMutex::new(())),
        };
        let summary = session.summary(libs.count(library_set), libs.has_v128_overlay());
        self.sessions
            .write()
            .insert(id, Arc::new(RwLock::new(session)));
        Ok(summary)
    }

    pub fn get_session(&self, session_id: &str) -> Result<Arc<RwLock<DocumentSession>>> {
        let id = Uuid::parse_str(session_id)
            .map_err(|_| H5pError::SessionNotFound(session_id.to_string()))?;
        self.sessions
            .read()
            .get(&id)
            .cloned()
            .ok_or_else(|| H5pError::SessionNotFound(session_id.to_string()))
    }

    pub fn session_summary(&self, session_id: &str) -> Result<DocumentSummary> {
        let arc = self.get_session(session_id)?;
        let libs = self.libraries();
        let s = arc.read();
        Ok(s.summary(libs.count(s.library_set), libs.has_v128_overlay()))
    }

    pub async fn close_session(&self, session_id: &str) -> Result<()> {
        let id = Uuid::parse_str(session_id)
            .map_err(|_| H5pError::SessionNotFound(session_id.to_string()))?;
        let arc = self.sessions.read().get(&id).cloned();
        if let Some(session_arc) = arc {
            let save_lock = session_arc.read().save_lock.clone();
            let _guard = save_lock.lock().await;
            self.sessions.write().remove(&id);
        }
        Ok(())
    }

    pub fn set_library_set(&self, session_id: &str, set: LibrarySet) -> Result<DocumentSummary> {
        let arc = self.get_session(session_id)?;
        let libs = self.libraries();
        let mut s = arc.write();
        s.library_set = set;
        s.library_view = libs.merged_view(set, Some(&s.embedded_libraries));
        Ok(s.summary(libs.count(set), libs.has_v128_overlay()))
    }

    pub fn set_dirty(&self, session_id: &str, dirty: bool) -> Result<()> {
        let arc = self.get_session(session_id)?;
        arc.write().dirty = dirty;
        Ok(())
    }

    pub fn reset_user_data(&self, session_id: &str) -> Result<()> {
        let arc = self.get_session(session_id)?;
        arc.write().user_data.clear();
        Ok(())
    }
}

impl WorkspaceManager {
    pub fn apply_editor_state(
        &self,
        session_id: &str,
        payload: SavePayload,
    ) -> Result<DocumentSummary> {
        let arc = self.get_session(session_id)?;
        let mut s = arc.write();
        let main_id = LibraryId::parse(&payload.main_library)
            .ok_or_else(|| H5pError::InvalidLibraryName(payload.main_library.clone()))?;

        let mut params = payload.params;
        promote_tmp_files(&mut params, &s.tmp_dir(), &s.content_dir())?;

        let view = Arc::clone(&s.library_view);
        let (preloaded_deps, _, missing) = resolve_package_libraries(&main_id, &params, &view);
        for id in &missing {
            tracing::warn!(library = %id, "Missing library while applying editor state");
        }

        merge_metadata_into_h5p_json(&mut s.h5p_json, &payload.metadata);
        s.h5p_json.main_library = main_id.machine_name.clone();
        s.h5p_json.preloaded_dependencies = preloaded_deps;
        if s.content_json != params {
            s.user_data.clear();
        }
        s.content_json = params;

        fs::create_dir_all(s.content_dir())?;
        fs::write(
            s.content_dir().join("content.json"),
            serde_json::to_vec_pretty(&s.content_json)?,
        )?;
        fs::write(
            s.work_dir.path().join("h5p.json"),
            serde_json::to_vec_pretty(&s.h5p_json)?,
        )?;

        let libs = self.libraries();
        Ok(s.summary(libs.count(s.library_set), libs.has_v128_overlay()))
    }

    pub async fn save_session(
        &self,
        session_id: &str,
        payload: SavePayload,
        target_override: Option<PathBuf>,
    ) -> Result<DocumentSummary> {
        let arc = self.get_session(session_id)?;
        let save_lock = arc.read().save_lock.clone();
        let _guard = save_lock.lock().await;

        let target_path = match target_override {
            Some(p) => p,
            None => arc.read().source_path.clone().ok_or_else(|| {
                H5pError::SaveFailed("No target path specified; use Save As".into())
            })?,
        };

        let main_id = LibraryId::parse(&payload.main_library)
            .ok_or_else(|| H5pError::InvalidLibraryName(payload.main_library.clone()))?;

        self.apply_editor_state(session_id, payload)?;

        let (h5p_json, content_json, content_dir, library_view, all_required_libs) = {
            let s = arc.read();
            let view = Arc::clone(&s.library_view);
            let (_, all_libs, missing) =
                resolve_package_libraries(&main_id, &s.content_json, &view);
            if !missing.is_empty() {
                let names = missing
                    .iter()
                    .map(|id| id.folder_name())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(H5pError::LibraryNotFound(names));
            }
            (
                s.h5p_json.clone(),
                s.content_json.clone(),
                s.content_dir(),
                view,
                all_libs,
            )
        };

        let target_clone = target_path.clone();
        tokio::task::spawn_blocking(move || {
            write_h5p_package_atomic(
                &target_clone,
                &h5p_json,
                &content_json,
                &content_dir,
                &library_view,
                &all_required_libs,
            )
        })
        .await
        .map_err(|e| H5pError::SaveFailed(e.to_string()))??;

        let libs = self.libraries();
        let mut s = arc.write();
        s.source_path = Some(target_path);
        s.dirty = false;
        Ok(s.summary(libs.count(s.library_set), libs.has_v128_overlay()))
    }
}

fn promote_tmp_files(val: &mut Value, tmp_dir: &Path, content_dir: &Path) -> Result<()> {
    match val {
        Value::Object(map) => {
            if let Some(Value::String(p)) = map.get_mut("path") {
                if let Some(clean_rel) = p.strip_suffix("#tmp") {
                    let clean_rel = clean_rel.trim_start_matches('/');
                    if clean_rel.contains("..") {
                        return Err(H5pError::SaveFailed(format!(
                            "Uploaded file path is unsafe: {clean_rel}"
                        )));
                    }
                    let src = tmp_dir.join(clean_rel);
                    let dst = content_dir.join(clean_rel);
                    if src.is_file() {
                        if let Some(parent) = dst.parent() {
                            fs::create_dir_all(parent)?;
                        }
                        fs::copy(&src, &dst)?;
                    } else if !dst.is_file() {
                        return Err(H5pError::SaveFailed(format!(
                            "Uploaded file is missing: {clean_rel}"
                        )));
                    }
                    *p = clean_rel.to_string();
                }
            }
            for v in map.values_mut() {
                promote_tmp_files(v, tmp_dir, content_dir)?;
            }
        }
        Value::Array(arr) => {
            for v in arr {
                promote_tmp_files(v, tmp_dir, content_dir)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn merge_metadata_into_h5p_json(h5p: &mut H5pJson, meta: &Value) {
    let Some(obj) = meta.as_object() else { return };
    if let Some(s) = obj.get("title").and_then(|v| v.as_str()) {
        h5p.title = s.to_string();
    }
    if let Some(s) = obj.get("defaultLanguage").and_then(|v| v.as_str()) {
        h5p.default_language = Some(s.to_string());
        h5p.language = s.to_string();
    }
    if let Some(s) = obj.get("license").and_then(|v| v.as_str()) {
        h5p.license = Some(s.to_string());
    }
    if let Some(s) = obj.get("licenseVersion").and_then(|v| v.as_str()) {
        h5p.license_version = Some(s.to_string());
    }
    if let Some(s) = obj.get("licenseExtras").and_then(|v| v.as_str()) {
        h5p.license_extras = Some(s.to_string());
    }
    if let Some(s) = obj.get("source").and_then(|v| v.as_str()) {
        h5p.source = Some(s.to_string());
    }
    if let Some(s) = obj.get("a11yTitle").and_then(|v| v.as_str()) {
        h5p.a11y_title = Some(s.to_string());
    }
    if let Some(s) = obj.get("authorComments").and_then(|v| v.as_str()) {
        h5p.author_comments = Some(s.to_string());
    }
    if let Some(s) = obj.get("extraTitle").and_then(|v| v.as_str()) {
        h5p.extra_title = Some(s.to_string());
    }
    if let Some(v) = obj.get("authors") {
        h5p.authors = Some(v.clone());
    }
    if let Some(v) = obj.get("changes") {
        h5p.changes = Some(v.clone());
    }
    if let Some(v) = obj.get("yearFrom") {
        h5p.year_from = Some(v.clone());
    }
    if let Some(v) = obj.get("yearTo") {
        h5p.year_to = Some(v.clone());
    }
}
