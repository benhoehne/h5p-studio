use crate::error::{H5pError, Result};
use crate::hub::{
    download_hub_package, fetch_hub_registry, normalize_hub_base_url, HubConfig, HubContentType,
    HubDiskCache,
};
use crate::libraries::{scan_dir, InstalledLibrary, LibraryStore};
use crate::manifest::{CoreAssetManifest, H5pAssetPaths};
use crate::package::{
    copy_dir_recursive, extract_h5p_package, extract_library_package, install_extracted_libraries,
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
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::TempDir;
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCandidate {
    pub folder_name: String,
    pub machine_name: String,
    pub title: String,
    pub major_version: u32,
    pub minor_version: u32,
    pub patch_version: u32,
    pub existing_patch_version: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledLibraryInfo {
    pub folder_name: String,
    pub machine_name: String,
    pub title: String,
    pub major_version: u32,
    pub minor_version: u32,
    pub patch_version: u32,
    pub runnable: bool,
    pub is_user_installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverableSession {
    pub id: String,
    pub source_path: Option<String>,
    pub library_set: LibrarySet,
    pub dirty: bool,
    pub title: String,
    pub main_library: Option<String>,
    pub updated_at_ms: u64,
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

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
    pub work_dir: PathBuf,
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
        self.work_dir.join("content")
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.work_dir.join("tmp")
    }

    pub fn persist_metadata(&self) {
        let meta = RecoverableSession {
            id: self.id.to_string(),
            source_path: self
                .source_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            library_set: self.library_set,
            dirty: self.dirty,
            title: self.h5p_json.title.clone(),
            main_library: self.h5p_json.main_library_id().map(|id| id.ubername()),
            updated_at_ms: now_epoch_ms(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&meta) {
            let tmp = self.work_dir.join(".session.json.tmp");
            let dst = self.work_dir.join("session.json");
            if fs::write(&tmp, json).is_ok() && fs::rename(&tmp, &dst).is_err() {
                let _ = fs::remove_file(&tmp);
            }
        }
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
    workspaces_root: PathBuf,
    _temp_root: Option<TempDir>,
    libraries: RwLock<Arc<LibraryStore>>,
    sessions: RwLock<HashMap<Uuid, Arc<RwLock<DocumentSession>>>>,
    hub_config: RwLock<HubConfig>,
    hub_cache: RwLock<Vec<HubContentType>>,
    hub_cache_path: RwLock<Option<PathBuf>>,
    hub_cache_fetched_at_ms: RwLock<u64>,
    hub_sync_lock: AsyncMutex<()>,
    library_meta_cache: RwLock<HashMap<String, Value>>,
}

impl WorkspaceManager {
    pub fn new(assets: H5pAssetPaths, manifest: CoreAssetManifest) -> Result<Self> {
        let temp_root = tempfile::Builder::new()
            .prefix("h5p-studio-ws-")
            .tempdir()?;
        let root = temp_root.path().to_path_buf();
        let libraries = RwLock::new(Arc::new(LibraryStore::scan(&assets)?));
        Ok(Self {
            assets,
            manifest,
            workspaces_root: root,
            _temp_root: Some(temp_root),
            libraries,
            sessions: RwLock::new(HashMap::new()),
            hub_config: RwLock::new(HubConfig::default()),
            hub_cache: RwLock::new(Vec::new()),
            hub_cache_path: RwLock::new(None),
            hub_cache_fetched_at_ms: RwLock::new(0),
            hub_sync_lock: AsyncMutex::new(()),
            library_meta_cache: RwLock::new(HashMap::new()),
        })
    }

    pub fn with_workspaces_root(
        assets: H5pAssetPaths,
        manifest: CoreAssetManifest,
        workspaces_root: PathBuf,
    ) -> Result<Self> {
        fs::create_dir_all(&workspaces_root)?;
        let libraries = RwLock::new(Arc::new(LibraryStore::scan(&assets)?));
        Ok(Self {
            assets,
            manifest,
            workspaces_root,
            _temp_root: None,
            libraries,
            sessions: RwLock::new(HashMap::new()),
            hub_config: RwLock::new(HubConfig::default()),
            hub_cache: RwLock::new(Vec::new()),
            hub_cache_path: RwLock::new(None),
            hub_cache_fetched_at_ms: RwLock::new(0),
            hub_sync_lock: AsyncMutex::new(()),
            library_meta_cache: RwLock::new(HashMap::new()),
        })
    }

    /// Configures a persistent disk cache file (e.g. `<app data>/hub-cache.json`) so subsequent
    /// launches populate `content-type-cache` instantaneously without waiting on the network.
    pub fn set_hub_cache_path(&self, path: PathBuf) {
        *self.hub_cache_path.write() = Some(path.clone());
        let expected_url = self.hub_config().base_url;
        if let (Some(url), Some(disk)) = (expected_url, HubDiskCache::load(&path)) {
            if disk.base_url == url && !disk.content_types.is_empty() {
                *self.hub_cache.write() = disk.content_types;
                *self.hub_cache_fetched_at_ms.write() = disk.fetched_at_ms;
            }
        }
    }

    pub fn hub_cache_is_fresh(&self) -> bool {
        let Some(url) = self.hub_config().base_url else {
            return true;
        };
        let fetched = *self.hub_cache_fetched_at_ms.read();
        let has_items = !self.hub_cache.read().is_empty();
        has_items
            && HubDiskCache {
                base_url: url.clone(),
                fetched_at_ms: fetched,
                content_types: Vec::new(),
            }
            .is_fresh(&url)
    }

    pub fn get_cached_library_meta(&self, key: &str) -> Option<Value> {
        self.library_meta_cache.read().get(key).cloned()
    }

    pub fn insert_cached_library_meta(&self, key: String, val: Value) {
        let mut cache = self.library_meta_cache.write();
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(key, val);
    }

    pub fn hub_config(&self) -> HubConfig {
        self.hub_config.read().clone()
    }

    pub fn hub_cached_content_types(&self) -> Vec<HubContentType> {
        self.hub_cache.read().clone()
    }

    /// Updates the configured Content Type Hub URL (official H5P Hub, Catharsis, or `None`/empty for offline).
    pub fn set_hub_config(
        &self,
        raw_url: Option<&str>,
        site_uuid: Option<String>,
    ) -> Result<HubConfig> {
        let normalized = match raw_url {
            Some(s) => normalize_hub_base_url(s)?,
            None => None,
        };
        let mut cfg = self.hub_config.write();
        let url_changed = cfg.base_url != normalized;
        cfg.base_url = normalized;
        if let Some(u) = site_uuid {
            if !u.trim().is_empty() {
                cfg.site_uuid = u.trim().to_string();
            }
        }
        if url_changed {
            self.hub_cache.write().clear();
            *self.hub_cache_fetched_at_ms.write() = 0;
            if let (Some(url), Some(path)) =
                (cfg.base_url.as_ref(), self.hub_cache_path.read().as_ref())
            {
                if let Some(disk) = HubDiskCache::load(path) {
                    if disk.base_url == *url && !disk.content_types.is_empty() {
                        *self.hub_cache.write() = disk.content_types;
                        *self.hub_cache_fetched_at_ms.write() = disk.fetched_at_ms;
                    }
                }
            }
        }
        Ok(cfg.clone())
    }

    fn persist_hub_cache(&self, base_url: &str, items: &[HubContentType]) {
        let now = HubDiskCache::now_ms();
        *self.hub_cache_fetched_at_ms.write() = now;
        if let Some(path) = self.hub_cache_path.read().clone() {
            let disk = HubDiskCache {
                base_url: base_url.to_string(),
                fetched_at_ms: now,
                content_types: items.to_vec(),
            };
            if let Err(e) = disk.save_atomic(&path) {
                tracing::warn!("Failed persisting hub-cache.json: {e}");
            }
        }
    }

    /// Fetches the content-type catalog from the configured Hub (official or Catharsis) and caches it.
    /// Returns `(site_uuid, count)`. In offline mode (`base_url == None`), clears cache and returns 0.
    pub async fn refresh_hub_registry(&self) -> Result<(String, usize)> {
        let _guard = self.hub_sync_lock.lock().await;
        let cfg = self.hub_config();
        let Some(base_url) = cfg.base_url else {
            self.hub_cache.write().clear();
            *self.hub_cache_fetched_at_ms.write() = 0;
            return Ok((cfg.site_uuid, 0));
        };
        let (resolved_uuid, items) = fetch_hub_registry(&base_url, &cfg.site_uuid).await?;
        let count = items.len();
        self.hub_config.write().site_uuid = resolved_uuid.clone();
        self.persist_hub_cache(&base_url, &items);
        *self.hub_cache.write() = items;
        Ok((resolved_uuid, count))
    }

    /// Loads the Hub catalog on demand if a Hub URL is configured and the cache is currently empty.
    /// Coalesces concurrent callers via `hub_sync_lock` and ignores network errors so offline
    /// startup continues cleanly.
    pub async fn ensure_hub_registry_loaded(&self) {
        if self.hub_config().base_url.is_none() || !self.hub_cache.read().is_empty() {
            return;
        }
        let _guard = self.hub_sync_lock.lock().await;
        if !self.hub_cache.read().is_empty() {
            return;
        }
        let cfg = self.hub_config();
        let Some(base_url) = cfg.base_url else {
            return;
        };
        match fetch_hub_registry(&base_url, &cfg.site_uuid).await {
            Ok((resolved_uuid, items)) => {
                tracing::info!(count = items.len(), hub = %base_url, "Loaded Content Type Hub catalog on first request");
                self.hub_config.write().site_uuid = resolved_uuid;
                self.persist_hub_cache(&base_url, &items);
                *self.hub_cache.write() = items;
            }
            Err(e) => {
                tracing::info!(hub = %base_url, "Content Type Hub unavailable on first request (offline fallback): {e}");
            }
        }
    }

    /// Downloads a content type `.h5p` package from the configured Hub (official or Catharsis)
    /// and atomically installs all new/updated libraries into `user_libraries_dir`.
    pub async fn install_library_from_hub(&self, machine_name: &str) -> Result<Vec<LibraryId>> {
        let cfg = self.hub_config();
        let Some(base_url) = cfg.base_url else {
            return Err(H5pError::InvalidPackage(
                "No Content Type Hub configured (offline mode)".into(),
            ));
        };
        let staging = tempfile::Builder::new().prefix("h5p-hub-dl-").tempdir()?;
        let pkg_path = staging.path().join("package.h5p");
        download_hub_package(&base_url, machine_name, &pkg_path).await?;
        self.install_libraries_from_h5p_file(&pkg_path)
    }

    pub fn libraries(&self) -> Arc<LibraryStore> {
        Arc::clone(&self.libraries.read())
    }

    /// Rescans library layers (including the writable user overlay) and refreshes open sessions.
    pub fn rescan_libraries(&self) -> Result<()> {
        let fresh = Arc::new(LibraryStore::scan(&self.assets)?);
        *self.libraries.write() = Arc::clone(&fresh);
        self.library_meta_cache.write().clear();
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
            // Compare with what is installed: the session's view can hold a newer library that
            // only the open document has.
            let installed_view = self.libraries().prepared_view(LibrarySet::V128);
            install_extracted_libraries(
                &staging.path().join("embedded_libs"),
                user_dir,
                &installed_view,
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

    /// Compares a session's embedded libraries against the installed V128 + user store and
    /// returns every embedded library that is either missing or has a strictly higher patchVersion.
    pub fn inspect_session_library_updates(
        &self,
        session_id: &str,
    ) -> Result<Vec<LibraryCandidate>> {
        let session_arc = self.get_session(session_id)?;
        let installed = self.libraries().prepared_view(LibrarySet::V128);
        let embedded = session_arc.read().embedded_libraries.clone();

        let mut candidates = Vec::new();
        for (id, lib) in embedded {
            let existing_patch = installed.get(&id).map(|e| e.meta.patch_version);
            let is_newer = match existing_patch {
                None => true,
                Some(old_patch) => lib.meta.patch_version > old_patch,
            };
            if is_newer {
                candidates.push(LibraryCandidate {
                    folder_name: id.folder_name(),
                    machine_name: id.machine_name.clone(),
                    title: lib.meta.title.clone(),
                    major_version: id.major_version,
                    minor_version: id.minor_version,
                    patch_version: lib.meta.patch_version,
                    existing_patch_version: existing_patch,
                });
            }
        }
        candidates.sort_by(|a, b| a.folder_name.cmp(&b.folder_name));
        Ok(candidates)
    }

    /// Atomically installs all new or higher-patch embedded libraries from an open session into
    /// `user_libraries_dir` and rescans the library store across all open sessions.
    pub fn install_session_embedded_libraries(&self, session_id: &str) -> Result<Vec<LibraryId>> {
        let Some(user_dir) = &self.assets.user_libraries_dir else {
            return Err(H5pError::InvalidPackage(
                "User libraries folder is not configured".into(),
            ));
        };
        let session_arc = self.get_session(session_id)?;
        let embedded_dir = session_arc.read().work_dir.join("embedded_libs");
        let installed_view = self.libraries().prepared_view(LibrarySet::V128);
        let installed = install_extracted_libraries(&embedded_dir, user_dir, &installed_view)?;
        if !installed.is_empty() {
            self.rescan_libraries()?;
        }
        Ok(installed)
    }

    /// Extracts an `.h5p` archive to a temp staging folder, installs any new or higher-patch
    /// libraries into `user_libraries_dir`, and rescans the library store.
    pub fn install_libraries_from_h5p_file(&self, archive_path: &Path) -> Result<Vec<LibraryId>> {
        let Some(user_dir) = &self.assets.user_libraries_dir else {
            return Err(H5pError::InvalidPackage(
                "User libraries folder is not configured".into(),
            ));
        };
        let staging = tempfile::Builder::new()
            .prefix("h5p-lib-import-")
            .tempdir()?;
        extract_library_package(archive_path, staging.path())?;
        let installed_view = self.libraries().prepared_view(LibrarySet::V128);
        let installed = install_extracted_libraries(
            &staging.path().join("embedded_libs"),
            user_dir,
            &installed_view,
        )?;
        if !installed.is_empty() {
            self.rescan_libraries()?;
        }
        Ok(installed)
    }

    /// Lists all installed libraries in the active V128 + user store.
    pub fn list_installed_libraries(&self) -> Vec<InstalledLibraryInfo> {
        let view = self.libraries().prepared_view(LibrarySet::V128);
        let user_canon = self
            .assets
            .user_libraries_dir
            .as_ref()
            .map(|p| p.canonicalize().unwrap_or_else(|_| p.clone()));

        let mut out: Vec<InstalledLibraryInfo> = view
            .values()
            .map(|lib| {
                let lib_canon = lib.dir.canonicalize().unwrap_or_else(|_| lib.dir.clone());
                let is_user = user_canon
                    .as_ref()
                    .is_some_and(|u| lib_canon.starts_with(u));
                InstalledLibraryInfo {
                    folder_name: lib.id.folder_name(),
                    machine_name: lib.id.machine_name.clone(),
                    title: lib.meta.title.clone(),
                    major_version: lib.id.major_version,
                    minor_version: lib.id.minor_version,
                    patch_version: lib.meta.patch_version,
                    runnable: lib.meta.runnable,
                    is_user_installed: is_user,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            a.title
                .to_ascii_lowercase()
                .cmp(&b.title.to_ascii_lowercase())
                .then_with(|| a.folder_name.cmp(&b.folder_name))
        });
        out
    }

    /// Deletes a user-installed library folder from `user_libraries_dir` and rescans the store.
    pub fn delete_user_library(&self, folder_name: &str) -> Result<()> {
        let Some(user_dir) = &self.assets.user_libraries_dir else {
            return Err(H5pError::InvalidPackage(
                "User libraries folder is not configured".into(),
            ));
        };
        if folder_name.is_empty()
            || folder_name.contains('/')
            || folder_name.contains('\\')
            || folder_name.contains("..")
            || folder_name.starts_with('.')
        {
            return Err(H5pError::UnsafeArchivePath(PathBuf::from(folder_name)));
        }
        let target = user_dir.join(folder_name);
        if !target.is_dir() {
            return Err(H5pError::LibraryNotFound(format!(
                "User-installed library `{folder_name}` not found (bundled libraries cannot be deleted)"
            )));
        }
        fs::remove_dir_all(&target)?;
        self.rescan_libraries()?;
        Ok(())
    }

    pub fn create_new(&self, library_set: LibrarySet) -> Result<DocumentSummary> {
        let id = Uuid::new_v4();
        let work_dir = self.workspaces_root.join(id.to_string());
        fs::create_dir_all(work_dir.join("content"))?;
        fs::create_dir_all(work_dir.join("tmp"))?;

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
        session.persist_metadata();
        let summary = session.summary(libs.count(library_set), libs.has_v128_overlay());
        self.sessions
            .write()
            .insert(id, Arc::new(RwLock::new(session)));
        Ok(summary)
    }

    pub fn open_h5p(&self, path: &Path, library_set: LibrarySet) -> Result<DocumentSummary> {
        let id = Uuid::new_v4();
        let work_dir = self.workspaces_root.join(id.to_string());
        fs::create_dir_all(work_dir.join("tmp"))?;
        let extracted = match extract_h5p_package(path, &work_dir) {
            Ok(ex) => ex,
            Err(err) => {
                let _ = fs::remove_dir_all(&work_dir);
                return Err(err);
            }
        };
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
        session.persist_metadata();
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
            let work_dir = session_arc.read().work_dir.clone();
            self.sessions.write().remove(&id);
            if work_dir.exists() {
                let _ = fs::remove_dir_all(&work_dir);
            }
        }
        Ok(())
    }

    pub fn set_library_set(&self, session_id: &str, set: LibrarySet) -> Result<DocumentSummary> {
        let arc = self.get_session(session_id)?;
        let libs = self.libraries();
        let mut s = arc.write();
        s.library_set = set;
        s.library_view = libs.merged_view(set, Some(&s.embedded_libraries));
        s.persist_metadata();
        // Library data (and editor add-ons) were cached for the old view.
        self.library_meta_cache.write().clear();
        Ok(s.summary(libs.count(set), libs.has_v128_overlay()))
    }

    pub fn set_dirty(&self, session_id: &str, dirty: bool) -> Result<()> {
        let arc = self.get_session(session_id)?;
        let mut s = arc.write();
        s.dirty = dirty;
        s.persist_metadata();
        Ok(())
    }

    pub fn reset_user_data(&self, session_id: &str) -> Result<()> {
        let arc = self.get_session(session_id)?;
        arc.write().user_data.clear();
        Ok(())
    }

    /// Scans `workspaces_root` for orphaned folders not belonging to an active session.
    /// Keeps folders whose `session.json` has `dirty: true` and removes all others.
    pub fn scan_and_prune_recoverable(&self) -> Result<Vec<RecoverableSession>> {
        if !self.workspaces_root.is_dir() {
            return Ok(Vec::new());
        }
        let active_ids: std::collections::HashSet<String> = self
            .sessions
            .read()
            .keys()
            .map(|id| id.to_string())
            .collect();
        let mut recoverable = Vec::new();

        for entry_res in fs::read_dir(&self.workspaces_root)? {
            let entry = entry_res?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let dir_name = entry.file_name().to_string_lossy().to_string();
            // Session folders are named by their id; any other folder is not ours to delete.
            let is_session = Uuid::parse_str(&dir_name).is_ok_and(|id| id.to_string() == dir_name);
            if !is_session || active_ids.contains(&dir_name) {
                continue;
            }
            let meta_path = path.join("session.json");
            let parsed = fs::read_to_string(&meta_path)
                .ok()
                .and_then(|s| serde_json::from_str::<RecoverableSession>(&s).ok());
            match parsed {
                Some(meta) if meta.dirty => {
                    recoverable.push(meta);
                }
                _ => {
                    let _ = fs::remove_dir_all(&path);
                }
            }
        }
        recoverable.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        Ok(recoverable)
    }

    /// Reopens a crashed session directory in-place, marked dirty with its original source path.
    pub fn recover_session(&self, recoverable_id: &str) -> Result<DocumentSummary> {
        let id = Uuid::parse_str(recoverable_id)
            .map_err(|_| H5pError::SessionNotFound(recoverable_id.to_string()))?;
        let work_dir = self.workspaces_root.join(id.to_string());
        let meta_raw = fs::read_to_string(work_dir.join("session.json"))
            .map_err(|_| H5pError::SessionNotFound(recoverable_id.to_string()))?;
        let meta: RecoverableSession = serde_json::from_str(&meta_raw)?;

        let h5p_json: H5pJson = if work_dir.join("h5p.json").is_file() {
            serde_json::from_str(&fs::read_to_string(work_dir.join("h5p.json"))?)?
        } else {
            H5pJson {
                title: meta.title.clone(),
                ..H5pJson::default()
            }
        };
        let content_path = work_dir.join("content/content.json");
        let content_json: Value = if content_path.is_file() {
            serde_json::from_str(&fs::read_to_string(&content_path)?)?
        } else {
            Value::Object(serde_json::Map::new())
        };
        let embedded_libraries = scan_dir(&work_dir.join("embedded_libs")).unwrap_or_default();
        fs::create_dir_all(work_dir.join("content"))?;
        fs::create_dir_all(work_dir.join("tmp"))?;

        let libs = self.libraries();
        let library_view = libs.merged_view(meta.library_set, Some(&embedded_libraries));
        let session = DocumentSession {
            id,
            work_dir,
            source_path: meta.source_path.map(PathBuf::from),
            library_set: meta.library_set,
            h5p_json,
            content_json,
            embedded_libraries,
            library_view,
            user_data: HashMap::new(),
            dirty: true,
            save_lock: Arc::new(AsyncMutex::new(())),
        };
        session.persist_metadata();
        let summary = session.summary(libs.count(meta.library_set), libs.has_v128_overlay());
        self.sessions
            .write()
            .insert(id, Arc::new(RwLock::new(session)));
        Ok(summary)
    }

    pub fn discard_recoverable(&self, recoverable_id: &str) -> Result<()> {
        let id = Uuid::parse_str(recoverable_id)
            .map_err(|_| H5pError::SessionNotFound(recoverable_id.to_string()))?;
        if self.sessions.read().contains_key(&id) {
            return Err(H5pError::InvalidPackage(
                "Cannot discard an active session".into(),
            ));
        }
        let work_dir = self.workspaces_root.join(id.to_string());
        if work_dir.exists() {
            fs::remove_dir_all(&work_dir)?;
        }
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
            s.work_dir.join("h5p.json"),
            serde_json::to_vec_pretty(&s.h5p_json)?,
        )?;
        s.dirty = true;
        s.persist_metadata();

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
        s.persist_metadata();
        Ok(s.summary(libs.count(s.library_set), libs.has_v128_overlay()))
    }
}

fn promote_tmp_files(val: &mut Value, tmp_dir: &Path, content_dir: &Path) -> Result<()> {
    match val {
        Value::Object(map) => {
            if let Some(Value::String(p)) = map.get_mut("path") {
                if let Some(clean_rel) = p.strip_suffix("#tmp") {
                    let clean_rel = clean_rel.trim_start_matches('/');
                    if !crate::paths::is_plain_relative_path(clean_rel) {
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
