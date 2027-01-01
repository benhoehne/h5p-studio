use crate::error::{H5pError, Result};
use crate::manifest::H5pAssetPaths;
use crate::types::{LibraryId, LibraryJson, LibrarySet};
use rayon::prelude::*;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct InstalledLibrary {
    pub id: LibraryId,
    pub meta: LibraryJson,
    pub dir: PathBuf,
}

/// A library found for a requested version, see [`LibraryStore::resolve_noting_version`].
#[derive(Debug, Clone, Copy)]
pub struct ResolvedLibrary<'a> {
    pub library: &'a InstalledLibrary,
    /// The requested minor version is not there; `library` is the newest one of the same major.
    pub other_minor: bool,
}

/// Zero-copy layered library index keyed by `(machineName, major, minor)`.
/// Supports multiple versions of the same library side by side and switches
/// instantaneously between `v128` and `classic` without copying files.
#[derive(Debug, Clone)]
pub struct LibraryStore {
    classic_view: Arc<HashMap<LibraryId, InstalledLibrary>>,
    v128_view: Arc<HashMap<LibraryId, InstalledLibrary>>,
    has_v128: bool,
}

impl LibraryStore {
    pub fn scan(paths: &H5pAssetPaths) -> Result<Self> {
        let bundled_dir = paths.bundled_libraries_dir();
        let bundled = if bundled_dir.is_dir() {
            scan_dir(&bundled_dir)?
        } else {
            HashMap::new()
        };
        let classic = if paths.classic_libraries_dir.is_dir() {
            scan_dir(&paths.classic_libraries_dir)?
        } else {
            HashMap::new()
        };
        let v128_overlay = match &paths.v128_libraries_dir {
            Some(dir) if dir.is_dir() => scan_dir(dir)?,
            _ => HashMap::new(),
        };
        let user_overlay = match &paths.user_libraries_dir {
            Some(dir) if dir.is_dir() => scan_dir(dir)?,
            _ => HashMap::new(),
        };
        let has_v128 = !v128_overlay.is_empty();

        let mut classic_map = classic.clone();
        for (k, v) in &user_overlay {
            classic_map.insert(k.clone(), v.clone());
        }

        let mut v128_map = classic;
        for (k, v) in v128_overlay {
            v128_map.insert(k, v);
        }
        for (k, v) in user_overlay {
            v128_map.insert(k, v);
        }

        add_newer(&mut classic_map, &bundled);
        add_newer(&mut v128_map, &bundled);

        Ok(Self {
            classic_view: Arc::new(classic_map),
            v128_view: Arc::new(v128_map),
            has_v128,
        })
    }

    pub fn has_v128_overlay(&self) -> bool {
        self.has_v128
    }

    pub fn count(&self, set: LibrarySet) -> usize {
        self.prepared_view(set).len()
    }

    /// Returns the shared pre-merged view for the given library set in O(1) without cloning.
    pub fn prepared_view(&self, set: LibrarySet) -> Arc<HashMap<LibraryId, InstalledLibrary>> {
        match set {
            LibrarySet::Classic => Arc::clone(&self.classic_view),
            LibrarySet::V128 => Arc::clone(&self.v128_view),
        }
    }

    /// Builds (or shares) a session's library view: the prepared installed view
    /// (`user > v128 > classic`, and a bundled library if it is missing there or older) plus the
    /// libraries embedded in the document. Where both have the same major.minor, the installed one
    /// is used unless the embedded patch is strictly newer,
    /// so opening and saving a file never puts an older patch into it. The view belongs to the
    /// session; nothing is installed.
    pub fn merged_view(
        &self,
        set: LibrarySet,
        session_libs: Option<&HashMap<LibraryId, InstalledLibrary>>,
    ) -> Arc<HashMap<LibraryId, InstalledLibrary>> {
        let prepared = self.prepared_view(set);
        let Some(local) = session_libs.filter(|m| !m.is_empty()) else {
            return prepared;
        };
        let mut out = HashMap::clone(&prepared);
        add_newer(&mut out, local);
        Arc::new(out)
    }

    pub fn resolve<'a>(
        view: &'a HashMap<LibraryId, InstalledLibrary>,
        id: &LibraryId,
    ) -> Option<&'a InstalledLibrary> {
        Self::resolve_noting_version(view, id).map(|found| found.library)
    }

    /// Like [`LibraryStore::resolve`], and tells whether another minor version than the one asked
    /// for was taken, because that one is not in the view.
    pub fn resolve_noting_version<'a>(
        view: &'a HashMap<LibraryId, InstalledLibrary>,
        id: &LibraryId,
    ) -> Option<ResolvedLibrary<'a>> {
        if let Some(library) = view.get(id) {
            return Some(ResolvedLibrary {
                library,
                other_minor: false,
            });
        }
        view.values()
            .filter(|lib| {
                lib.id.machine_name == id.machine_name && lib.id.major_version == id.major_version
            })
            .max_by_key(|lib| (lib.id.minor_version, lib.meta.patch_version))
            .map(|library| ResolvedLibrary {
                library,
                other_minor: true,
            })
    }

    pub fn latest_by_machine(
        view: &HashMap<LibraryId, InstalledLibrary>,
    ) -> Vec<&InstalledLibrary> {
        let mut best: HashMap<&str, &InstalledLibrary> = HashMap::new();
        for lib in view.values() {
            let key = lib.id.machine_name.as_str();
            let replace = match best.get(key) {
                None => true,
                Some(cur) => {
                    (
                        lib.id.major_version,
                        lib.id.minor_version,
                        lib.meta.patch_version,
                    ) > (
                        cur.id.major_version,
                        cur.id.minor_version,
                        cur.meta.patch_version,
                    )
                }
            };
            if replace {
                best.insert(key, lib);
            }
        }
        let mut list: Vec<&InstalledLibrary> = best.into_values().collect();
        list.sort_by(|a, b| {
            a.meta
                .title
                .to_lowercase()
                .cmp(&b.meta.title.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn collect_dependencies(
        view: &HashMap<LibraryId, InstalledLibrary>,
        roots: &[LibraryId],
        include_editor: bool,
        include_dynamic: bool,
    ) -> (Vec<InstalledLibrary>, Vec<LibraryId>) {
        let mut visited = HashSet::new();
        let mut missing_set = HashSet::new();
        let mut ordered = Vec::new();
        for root in roots {
            visit_deps(
                view,
                root,
                include_editor,
                include_dynamic,
                &mut visited,
                &mut missing_set,
                &mut ordered,
            );
        }
        let mut missing: Vec<LibraryId> = missing_set.into_iter().collect();
        missing.sort();
        (ordered, missing)
    }
}

/// Adds the libraries of `other` that are missing in `view` or have a newer patch than there.
fn add_newer(
    view: &mut HashMap<LibraryId, InstalledLibrary>,
    other: &HashMap<LibraryId, InstalledLibrary>,
) {
    for (id, library) in other {
        let is_newer = view
            .get(id)
            .is_none_or(|present| library.meta.patch_version > present.meta.patch_version);
        if is_newer {
            view.insert(id.clone(), library.clone());
        }
    }
}

fn visit_deps(
    view: &HashMap<LibraryId, InstalledLibrary>,
    id: &LibraryId,
    include_editor: bool,
    include_dynamic: bool,
    visited: &mut HashSet<LibraryId>,
    missing: &mut HashSet<LibraryId>,
    ordered: &mut Vec<InstalledLibrary>,
) {
    let Some(lib) = LibraryStore::resolve(view, id) else {
        missing.insert(id.clone());
        return;
    };
    if !visited.insert(lib.id.clone()) {
        return;
    }
    for dep in &lib.meta.preloaded_dependencies {
        visit_deps(
            view,
            &dep.id(),
            include_editor,
            include_dynamic,
            visited,
            missing,
            ordered,
        );
    }
    if include_editor {
        for dep in &lib.meta.editor_dependencies {
            visit_deps(
                view,
                &dep.id(),
                include_editor,
                include_dynamic,
                visited,
                missing,
                ordered,
            );
        }
    }
    if include_dynamic {
        for dep in &lib.meta.dynamic_dependencies {
            visit_deps(
                view,
                &dep.id(),
                include_editor,
                include_dynamic,
                visited,
                missing,
                ordered,
            );
        }
    }
    ordered.push(lib.clone());
}

/// Scans a single directory of `<machineName>-<major>.<minor>/library.json` folders in parallel.
/// Hidden folders belong to a running installation.
pub fn scan_dir(root: &Path) -> Result<HashMap<LibraryId, InstalledLibrary>> {
    let entries: Vec<PathBuf> = std::fs::read_dir(root)?
        .filter_map(|e| e.ok())
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();

    let loaded: Vec<InstalledLibrary> = entries
        .par_iter()
        .filter_map(|dir| {
            let lib_json = dir.join("library.json");
            let text = std::fs::read_to_string(&lib_json).ok()?;
            let meta: LibraryJson = serde_json::from_str(&text).ok()?;
            let id = meta.id();
            Some(InstalledLibrary {
                id,
                meta,
                dir: dir.clone(),
            })
        })
        .collect();

    let mut map = HashMap::with_capacity(loaded.len());
    for lib in loaded {
        map.insert(lib.id.clone(), lib);
    }
    Ok(map)
}

impl InstalledLibrary {
    pub fn read_semantics(&self) -> Result<Value> {
        let path = self.dir.join("semantics.json");
        if !path.is_file() {
            return Ok(Value::Array(Vec::new()));
        }
        let raw = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn read_language_raw(&self, lang: &str) -> Option<String> {
        let is_code = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'_';
        if !lang.bytes().all(is_code) {
            return None;
        }
        let lang_dir = self.dir.join("language");
        let candidate = lang_dir.join(format!("{lang}.json"));
        if candidate.is_file() {
            return std::fs::read_to_string(candidate).ok();
        }
        if let Some((base, _)) = lang.split_once('-') {
            let base_file = lang_dir.join(format!("{base}.json"));
            if base_file.is_file() {
                return std::fs::read_to_string(base_file).ok();
            }
        }
        None
    }

    pub fn list_languages(&self) -> Vec<String> {
        let lang_dir = self.dir.join("language");
        let Ok(rd) = std::fs::read_dir(lang_dir) else {
            return Vec::new();
        };
        let mut langs: Vec<String> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                name.strip_suffix(".json").map(|s| s.to_string())
            })
            .collect();
        langs.sort();
        langs
    }

    pub fn has_file(&self, rel: &str) -> bool {
        self.dir.join(rel).is_file()
    }

    pub fn safe_file_path(&self, rel: &str) -> Result<PathBuf> {
        let clean = rel.trim_start_matches('/');
        if !crate::paths::is_plain_relative_path(clean) {
            return Err(H5pError::UnsafeArchivePath(PathBuf::from(rel)));
        }
        let full = self.dir.join(clean);
        if full.is_file() {
            Ok(full)
        } else {
            Err(H5pError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("Library file not found: {}/{}", self.id, clean),
            )))
        }
    }
}
