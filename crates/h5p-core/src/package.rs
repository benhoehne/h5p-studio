use crate::error::{H5pError, Result};
use crate::libraries::{scan_dir, InstalledLibrary, LibraryStore};
use crate::types::{H5pJson, LibraryDependency, LibraryId};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const MAX_ARCHIVE_ENTRIES: usize = 20_000;
pub const MAX_ARCHIVE_FILE_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_ARCHIVE_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct ExtractionLimits {
    pub max_entries: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for ExtractionLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_ARCHIVE_ENTRIES,
            max_file_bytes: MAX_ARCHIVE_FILE_BYTES,
            max_total_bytes: MAX_ARCHIVE_TOTAL_BYTES,
        }
    }
}

pub struct ExtractedPackage {
    pub h5p_json: H5pJson,
    pub content_json: Value,
    pub embedded_libraries: HashMap<LibraryId, InstalledLibrary>,
}

/// Safely extracts an `.h5p` ZIP archive into `work_dir` with zip-slip protection and default limits.
pub fn extract_h5p_package(archive_path: &Path, work_dir: &Path) -> Result<ExtractedPackage> {
    extract_h5p_package_with_limits(archive_path, work_dir, ExtractionLimits::default())
}

/// Safely extracts an `.h5p` ZIP archive into `work_dir` enforcing entry count and byte limits.
pub fn extract_h5p_package_with_limits(
    archive_path: &Path,
    work_dir: &Path,
    limits: ExtractionLimits,
) -> Result<ExtractedPackage> {
    extract_archive_entries(archive_path, work_dir, limits)?;

    let h5p_json_path = work_dir.join("h5p.json");
    if !h5p_json_path.is_file() {
        return Err(H5pError::InvalidPackage(
            "Missing h5p.json in archive".into(),
        ));
    }
    let h5p_json: H5pJson = serde_json::from_str(&fs::read_to_string(&h5p_json_path)?)?;

    let content_json_path = work_dir.join("content").join("content.json");
    if !content_json_path.is_file() {
        return Err(H5pError::InvalidPackage(
            "Missing content/content.json in archive".into(),
        ));
    }
    let content_json: Value = serde_json::from_str(&fs::read_to_string(&content_json_path)?)?;

    let embedded_libraries = scan_dir(&work_dir.join("embedded_libs")).unwrap_or_default();

    Ok(ExtractedPackage {
        h5p_json,
        content_json,
        embedded_libraries,
    })
}

/// Safely extracts an `.h5p` archive used only as a library carrier (Hub download or library
/// upload) into `work_dir`. Unlike [`extract_h5p_package`], `h5p.json` and `content/` are
/// optional, matching H5P core's `isValidPackage($skipContent = TRUE)`: some Hubs serve
/// library-only packages. Library folders land in `work_dir/embedded_libs`; fails if the
/// archive contains no library folder with a `library.json`.
pub fn extract_library_package(
    archive_path: &Path,
    work_dir: &Path,
) -> Result<HashMap<LibraryId, InstalledLibrary>> {
    extract_archive_entries(archive_path, work_dir, ExtractionLimits::default())?;
    let libraries = scan_dir(&work_dir.join("embedded_libs")).unwrap_or_default();
    if libraries.is_empty() {
        return Err(H5pError::InvalidPackage(
            "Package contains no H5P libraries (no folder with library.json)".into(),
        ));
    }
    Ok(libraries)
}

/// Extracts all archive entries with zip-slip protection and limits: `h5p.json` and
/// `content/**` go to `work_dir`, every other entry to `work_dir/embedded_libs`.
fn extract_archive_entries(
    archive_path: &Path,
    work_dir: &Path,
    limits: ExtractionLimits,
) -> Result<()> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;

    if archive.len() > limits.max_entries {
        return Err(H5pError::InvalidPackage(format!(
            "Archive has {} entries, exceeding limit of {}",
            archive.len(),
            limits.max_entries
        )));
    }

    let content_dir = work_dir.join("content");
    let embedded_libs_dir = work_dir.join("embedded_libs");
    fs::create_dir_all(&content_dir)?;
    fs::create_dir_all(&embedded_libs_dir)?;

    let mut total_bytes: u64 = 0;
    let mut created_dirs: HashSet<PathBuf> = HashSet::new();
    created_dirs.insert(content_dir.clone());
    created_dirs.insert(embedded_libs_dir.clone());

    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err(H5pError::UnsafeArchivePath(PathBuf::from(entry.name())));
        };
        if rel_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir))
        {
            return Err(H5pError::UnsafeArchivePath(rel_path));
        }

        if !entry.is_dir() && entry.size() > limits.max_file_bytes {
            return Err(H5pError::InvalidPackage(format!(
                "Archive entry `{}` size {} exceeds per-file limit of {} bytes",
                rel_path.display(),
                entry.size(),
                limits.max_file_bytes
            )));
        }

        let target = if rel_path == Path::new("h5p.json") || rel_path.starts_with("content") {
            work_dir.join(&rel_path)
        } else {
            embedded_libs_dir.join(&rel_path)
        };

        if entry.is_dir() {
            if created_dirs.insert(target.clone()) {
                fs::create_dir_all(&target)?;
            }
        } else {
            if let Some(parent) = target.parent() {
                if !created_dirs.contains(parent) {
                    fs::create_dir_all(parent)?;
                    created_dirs.insert(parent.to_path_buf());
                }
            }
            let out_file = File::create(&target)?;
            let mut out = io::BufWriter::with_capacity(64 * 1024, out_file);
            let remaining_total = limits.max_total_bytes.saturating_sub(total_bytes);
            let max_this_entry = limits.max_file_bytes.min(remaining_total);
            let mut limited = entry.take(max_this_entry.saturating_add(1));
            let written = io::copy(&mut limited, &mut out)?;
            out.flush()?;
            if written > limits.max_file_bytes {
                return Err(H5pError::InvalidPackage(format!(
                    "Archive entry `{}` exceeds per-file limit of {} bytes",
                    rel_path.display(),
                    limits.max_file_bytes
                )));
            }
            total_bytes = total_bytes.saturating_add(written);
            if total_bytes > limits.max_total_bytes {
                return Err(H5pError::InvalidPackage(format!(
                    "Archive uncompressed size exceeds total limit of {} bytes",
                    limits.max_total_bytes
                )));
            }
        }
    }
    Ok(())
}

/// Validates and atomically installs extracted library directories into `user_libs_dir`.
/// Returns the list of newly installed or patch-upgraded library IDs.
pub fn install_extracted_libraries(
    embedded_libs_dir: &Path,
    user_libs_dir: &Path,
    existing_view: &HashMap<LibraryId, InstalledLibrary>,
) -> Result<Vec<LibraryId>> {
    if !embedded_libs_dir.is_dir() {
        return Ok(Vec::new());
    }
    fs::create_dir_all(user_libs_dir)?;

    let mut candidates: Vec<(PathBuf, crate::types::LibraryJson)> = Vec::new();
    for entry_res in fs::read_dir(embedded_libs_dir)? {
        let entry = entry_res?;
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let folder_name = entry.file_name().to_string_lossy().to_string();
        if folder_name.starts_with('.') {
            continue;
        }
        let lib_json_path = dir.join("library.json");
        if !lib_json_path.is_file() {
            continue;
        }
        let raw = fs::read_to_string(&lib_json_path)?;
        let meta: crate::types::LibraryJson = serde_json::from_str(&raw).map_err(|e| {
            H5pError::InvalidPackage(format!("Invalid library.json in `{folder_name}`: {e}"))
        })?;
        let expected_folder = meta.id().folder_name();
        if folder_name != expected_folder {
            return Err(H5pError::InvalidPackage(format!(
                "Library folder `{folder_name}` does not match library.json `{expected_folder}`"
            )));
        }
        if let Some(add_to) = &meta.add_to {
            tracing::debug!(
                library = %expected_folder,
                add_to = %add_to,
                "Uploaded library declares addTo (applied via find_matching_addons)"
            );
        }
        candidates.push((dir, meta));
    }

    let mut installed = Vec::new();
    for (src_dir, meta) in candidates {
        let id = meta.id();
        if let Some(existing) = existing_view.get(&id) {
            if existing.meta.patch_version >= meta.patch_version {
                continue;
            }
        }
        let folder = id.folder_name();
        let tmp_dir = user_libs_dir.join(format!(".{folder}.{}.tmp", uuid::Uuid::new_v4()));
        let final_dir = user_libs_dir.join(&folder);

        if let Err(err) = copy_dir_recursive(&src_dir, &tmp_dir) {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(err);
        }

        let backup_dir = if final_dir.exists() {
            let b = user_libs_dir.join(format!(".{folder}.{}.old", uuid::Uuid::new_v4()));
            if let Err(err) = fs::rename(&final_dir, &b) {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err(H5pError::Io(err));
            }
            Some(b)
        } else {
            None
        };

        if let Err(err) = fs::rename(&tmp_dir, &final_dir) {
            let _ = fs::remove_dir_all(&tmp_dir);
            if let Some(b) = backup_dir {
                let _ = fs::rename(&b, &final_dir);
            }
            return Err(H5pError::Io(err));
        }
        if let Some(b) = backup_dir {
            let _ = fs::remove_dir_all(&b);
        }
        installed.push(id);
    }

    Ok(installed)
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry_res in WalkDir::new(src) {
        let entry = entry_res.map_err(|e| {
            H5pError::InvalidPackage(format!(
                "Failed to read {}: {e}",
                e.path().unwrap_or(src).display()
            ))
        })?;
        let path = entry.path();
        if path == src {
            continue;
        }
        let rel = path
            .strip_prefix(src)
            .map_err(|e| H5pError::InvalidPackage(e.to_string()))?;
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(path, &target)?;
        }
    }
    Ok(())
}

/// Recursively finds sub-content library references inside `content.json`.
/// Only objects containing both a string `"library"` and a `"params"` key are treated as
/// H5P sub-content references, avoiding false positives on unrelated text fields named `"library"`.
pub fn find_libraries_in_params(val: &Value, out: &mut HashSet<LibraryId>) {
    match val {
        Value::Object(map) => {
            if map.contains_key("params") {
                if let Some(Value::String(s)) = map.get("library") {
                    if let Some(id) = LibraryId::parse(s) {
                        out.insert(id);
                    }
                }
            }
            for v in map.values() {
                find_libraries_in_params(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                find_libraries_in_params(v, out);
            }
        }
        _ => {}
    }
}

fn collect_json_strings<'a>(val: &'a Value, out: &mut Vec<&'a str>) {
    match val {
        Value::String(s) => out.push(s.as_str()),
        Value::Array(arr) => {
            for v in arr {
                collect_json_strings(v, out);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                collect_json_strings(v, out);
            }
        }
        _ => {}
    }
}

/// Decides which files under `content/` to include when saving an `.h5p` archive.
/// Returns `(kept_rel_paths, pruned_rel_paths)` using `/` separators relative to `content_dir`.
///
/// Conservative rule:
/// - Always keep `content.json` and every file directly inside `content/`.
/// - Keep any file in a subfolder when its path relative to `content/` occurs in any string
///   value of `content_json`.
/// - Everything else is left out of the archive (and never deleted from `content_dir`).
pub fn select_content_files_to_keep(
    content_dir: &Path,
    content_json: &Value,
) -> Result<(HashSet<String>, Vec<String>)> {
    let mut strings = Vec::new();
    collect_json_strings(content_json, &mut strings);

    let mut kept = HashSet::new();
    let mut pruned = Vec::new();

    if !content_dir.is_dir() {
        return Ok((kept, pruned));
    }

    for entry_res in WalkDir::new(content_dir) {
        let entry = entry_res.map_err(|e| {
            let err_path = e.path().unwrap_or(content_dir);
            H5pError::SaveFailed(format!("Failed to read {}: {e}", err_path.display()))
        })?;
        let path = entry.path();
        if path == content_dir || !entry.file_type().is_file() {
            continue;
        }
        let rel = path
            .strip_prefix(content_dir)
            .map_err(|e| H5pError::SaveFailed(e.to_string()))?;
        let name = rel.to_string_lossy().replace('\\', "/");
        // Intentionally skip dotfiles and hidden directories (e.g. .DS_Store, .git).
        if name.starts_with('.') || name.contains("/.") {
            continue;
        }
        let is_top_level = !name.contains('/');
        if name == "content.json"
            || is_top_level
            || strings.iter().any(|s| s.contains(name.as_str()))
        {
            kept.insert(name);
        } else {
            pruned.push(name);
        }
    }
    pruned.sort();
    Ok((kept, pruned))
}

/// Atomically writes a complete `.h5p` archive via temp file + `sync_all()` + ZIP verification + `rename()`.
pub fn write_h5p_package_atomic(
    target_path: &Path,
    h5p_json: &H5pJson,
    content_json: &Value,
    content_dir: &Path,
    library_view: &HashMap<LibraryId, InstalledLibrary>,
    all_required_libs: &[InstalledLibrary],
) -> Result<()> {
    let parent = target_path
        .parent()
        .ok_or_else(|| H5pError::SaveFailed("Target path has no parent directory".into()))?;
    fs::create_dir_all(parent)?;

    let (kept_content_files, pruned_files) =
        select_content_files_to_keep(content_dir, content_json)?;

    let file_name = target_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("content.h5p");
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));

    let write_result = (|| -> Result<()> {
        let tmp_file = File::create(&tmp_path)?;
        let mut zip = ZipWriter::new(tmp_file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut entries_written: usize = 0;

        zip.start_file("h5p.json", opts)?;
        zip.write_all(&serde_json::to_vec_pretty(&h5p_json.to_package_json()?)?)?;
        entries_written += 1;

        if content_dir.is_dir() {
            entries_written += add_dir_to_zip(
                &mut zip,
                content_dir,
                "content",
                opts,
                Some(&kept_content_files),
            )?;
        }

        let mut written_dirs = HashSet::new();
        for lib in all_required_libs {
            let folder = lib.id.folder_name();
            if written_dirs.insert(folder.clone()) {
                let resolved_dir = library_view
                    .get(&lib.id)
                    .map(|l| l.dir.as_path())
                    .unwrap_or(lib.dir.as_path());
                entries_written += add_dir_to_zip(&mut zip, resolved_dir, &folder, opts, None)?;
            }
        }

        let file = zip.finish()?;
        file.sync_all()?;
        drop(file);

        // Verify the written archive before replacing target_path.
        let verify_file = File::open(&tmp_path)?;
        let mut archive = ZipArchive::new(verify_file)?;
        if archive.by_name("h5p.json").is_err() {
            return Err(H5pError::SaveFailed(
                "Saved archive verification failed: missing h5p.json".into(),
            ));
        }
        if archive.by_name("content/content.json").is_err() {
            return Err(H5pError::SaveFailed(
                "Saved archive verification failed: missing content/content.json".into(),
            ));
        }
        if archive.len() != entries_written {
            return Err(H5pError::SaveFailed(format!(
                "Saved archive verification failed: expected {entries_written} entries, found {}",
                archive.len()
            )));
        }
        Ok(())
    })();

    match write_result {
        Ok(()) => {
            if let Err(err) = fs::rename(&tmp_path, target_path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(H5pError::Io(err));
            }
            #[cfg(unix)]
            {
                File::open(parent)?.sync_all()?;
            }
            tracing::info!(
                pruned_count = pruned_files.len(),
                pruned_files = ?pruned_files,
                "Saved H5P archive (unused media pruning)"
            );
            Ok(())
        }
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            Err(err)
        }
    }
}

fn add_dir_to_zip(
    zip: &mut ZipWriter<File>,
    src_dir: &Path,
    zip_prefix: &str,
    opts: SimpleFileOptions,
    allowed_files: Option<&HashSet<String>>,
) -> Result<usize> {
    let mut count: usize = 0;
    for entry_res in WalkDir::new(src_dir) {
        let entry = entry_res.map_err(|e| {
            let err_path = e.path().unwrap_or(src_dir);
            H5pError::SaveFailed(format!("Failed to read {}: {e}", err_path.display()))
        })?;
        let path = entry.path();
        if path == src_dir {
            continue;
        }
        let rel = path
            .strip_prefix(src_dir)
            .map_err(|e| H5pError::SaveFailed(e.to_string()))?;
        let name = rel.to_string_lossy().replace('\\', "/");
        // Intentionally skip dotfiles and hidden directories (e.g. .DS_Store, .git).
        if name.starts_with('.') || name.contains("/.") {
            continue;
        }
        let zip_path = format!("{zip_prefix}/{name}");
        // Files only, like H5P's own export: H5P's validator checks every entry containing a `/`
        // against the file extension whitelist, so a directory entry such as `H5P.Foo-1.0/styles/`
        // makes Drupal, Moodle and WordPress reject the whole package.
        if entry.file_type().is_file() {
            if let Some(files) = allowed_files {
                if !files.contains(&name) {
                    continue;
                }
            }
            let mut f = File::open(path).map_err(|e| {
                H5pError::SaveFailed(format!("Failed to open {}: {e}", path.display()))
            })?;
            zip.start_file(zip_path, opts)?;
            io::copy(&mut f, zip)?;
            count += 1;
        }
    }
    Ok(count)
}

/// Converts a PHP/PCRE pattern such as `/\\$\\$.+\\$\\$/i` into a Rust regex.
/// Returns `None` for unsupported flags or patterns that fail to compile.
pub fn php_regex_to_rust(pattern: &str) -> Option<regex::Regex> {
    let open = pattern.chars().next()?;
    if open.is_alphanumeric() || open == '\\' || open.is_whitespace() {
        return None;
    }
    let close = match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        c => c,
    };
    let body_start = open.len_utf8();
    let end = pattern[body_start..].rfind(close)? + body_start;
    let body = &pattern[body_start..end];
    let flags = &pattern[end + close.len_utf8()..];
    let mut inline = String::new();
    for f in flags.chars() {
        match f {
            'i' | 'm' | 's' | 'x' => {
                if !inline.contains(f) {
                    inline.push(f);
                }
            }
            'u' => {}
            _ => return None,
        }
    }
    let full = if inline.is_empty() {
        body.to_string()
    } else {
        format!("(?{inline}){body}")
    };
    regex::Regex::new(&full).ok()
}

fn any_string_matches(val: &Value, re: &regex::Regex) -> bool {
    match val {
        Value::String(s) => re.is_match(s),
        Value::Array(arr) => arr.iter().any(|v| any_string_matches(v, re)),
        Value::Object(map) => map.values().any(|v| any_string_matches(v, re)),
        _ => false,
    }
}

/// Returns the addon libraries (libraries declaring `addTo.content.types[].text.regex`)
/// whose regex matches any string value in `params`, mirroring `H5PCore::textAddonMatches`.
/// Only the latest installed version of each addon is considered.
pub fn find_matching_addons(
    params: &Value,
    view: &HashMap<LibraryId, InstalledLibrary>,
) -> Vec<LibraryId> {
    let mut out = Vec::new();
    for lib in LibraryStore::latest_by_machine(view) {
        let Some(types) = lib
            .meta
            .add_to
            .as_ref()
            .and_then(|a| a.pointer("/content/types"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for pattern in types
            .iter()
            .filter_map(|t| t.pointer("/text/regex").and_then(Value::as_str))
        {
            let Some(re) = php_regex_to_rust(pattern) else {
                tracing::warn!(
                    library = %lib.id.folder_name(),
                    pattern,
                    "Skipping addTo regex that is unsupported or invalid"
                );
                continue;
            };
            if any_string_matches(params, &re) {
                out.push(lib.id.clone());
                break;
            }
        }
    }
    out
}

/// Like [`find_matching_addons`], but leaves out addons whose machine name is already among
/// `existing` (e.g. a version pinned in h5p.json), so an addon is never loaded in two versions.
pub fn find_missing_addons<'a>(
    params: &Value,
    view: &HashMap<LibraryId, InstalledLibrary>,
    existing: impl IntoIterator<Item = &'a LibraryId>,
) -> Vec<LibraryId> {
    let present: HashSet<&str> = existing
        .into_iter()
        .map(|id| id.machine_name.as_str())
        .collect();
    find_matching_addons(params, view)
        .into_iter()
        .filter(|id| !present.contains(id.machine_name.as_str()))
        .collect()
}

/// Content types whose editor shows rendered content (the Drag & Drop canvas, slides, video
/// interactions). H5P.MathDisplay is loaded with their editor so formulas are typeset as in the
/// player. This is the list Lumi configures as `editorAddons` in h5p-nodejs-library.
pub const MATH_DISPLAY_EDITOR_TARGETS: [&str; 3] = [
    "H5P.DragQuestion",
    "H5P.CoursePresentation",
    "H5P.InteractiveVideo",
];

/// Returns the add-ons to load with the editor of `machine_name`, latest installed version of
/// each: H5P.MathDisplay for [`MATH_DISPLAY_EDITOR_TARGETS`], and any library that declares
/// `addTo.editor.machineNames` containing `machine_name` or `*` (an h5p-nodejs-library extension).
pub fn find_editor_addons(
    machine_name: &str,
    view: &HashMap<LibraryId, InstalledLibrary>,
) -> Vec<LibraryId> {
    let mut out: Vec<LibraryId> = LibraryStore::latest_by_machine(view)
        .into_iter()
        .filter(|lib| lib.id.machine_name != machine_name)
        .filter(|lib| {
            let declared = lib
                .meta
                .add_to
                .as_ref()
                .and_then(|a| a.pointer("/editor/machineNames"))
                .and_then(Value::as_array)
                .is_some_and(|names| {
                    names
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|n| n == machine_name || n == "*")
                });
            declared
                || (lib.id.machine_name == "H5P.MathDisplay"
                    && MATH_DISPLAY_EDITOR_TARGETS.contains(&machine_name))
        })
        .map(|lib| lib.id.clone())
        .collect();
    out.sort();
    out
}

/// Libraries a player has to load for a content, in load order: the dependencies listed in
/// h5p.json in their order, then libraries only the content mentions (sorted), missing addons and
/// the main library. The order decides which of two equally specific CSS rules wins, so it must
/// not depend on hashing.
pub fn player_root_libraries(
    h5p_json: &H5pJson,
    main_lib: &LibraryId,
    params: &Value,
    view: &HashMap<LibraryId, InstalledLibrary>,
) -> Vec<LibraryId> {
    let mut roots: Vec<LibraryId> = h5p_json
        .preloaded_dependencies
        .iter()
        .map(|d| d.id())
        .collect();
    let listed: HashSet<LibraryId> = roots.iter().cloned().collect();
    roots.extend(
        sorted_libraries_in_params(params)
            .into_iter()
            .filter(|id| !listed.contains(id)),
    );
    let addons = find_missing_addons(params, view, &roots);
    roots.extend(addons);
    roots.push(main_lib.clone());
    roots
}

fn sorted_libraries_in_params(params: &Value) -> Vec<LibraryId> {
    let mut found = HashSet::new();
    find_libraries_in_params(params, &mut found);
    let mut sorted: Vec<LibraryId> = found.into_iter().collect();
    sorted.sort();
    sorted
}

pub fn resolve_package_libraries(
    main_lib: &LibraryId,
    params: &Value,
    view: &HashMap<LibraryId, InstalledLibrary>,
) -> (
    Vec<LibraryDependency>,
    Vec<InstalledLibrary>,
    Vec<LibraryId>,
) {
    let mut roots = sorted_libraries_in_params(params);
    roots.push(main_lib.clone());
    let addons = find_missing_addons(params, view, &roots);
    roots.extend(addons);

    let (preloaded, _) = LibraryStore::collect_dependencies(view, &roots, false, false);
    let preloaded_deps = preloaded
        .iter()
        .map(|l| LibraryDependency::from_id(&l.id))
        .collect();
    let (all_for_zip, missing) = LibraryStore::collect_dependencies(view, &roots, true, true);
    (preloaded_deps, all_for_zip, missing)
}

#[cfg(test)]
mod addon_tests {
    use super::*;
    use serde_json::json;

    const MATH_RE: &str = r"/\$\$.+\$\$|\\\[.+\\\]|\\\(.+\\\)/";

    fn lib(
        name: &str,
        major: u32,
        minor: u32,
        patch: u32,
        regex: Option<&str>,
    ) -> InstalledLibrary {
        let mut j = json!({
            "title": name, "machineName": name, "majorVersion": major,
            "minorVersion": minor, "patchVersion": patch, "runnable": 0
        });
        if let Some(r) = regex {
            j["addTo"] = json!({"content": {"types": [{"text": {"regex": r}}]}});
        }
        let meta: crate::types::LibraryJson = serde_json::from_value(j).unwrap();
        InstalledLibrary {
            id: meta.id(),
            meta,
            dir: PathBuf::new(),
        }
    }

    fn view(libs: Vec<InstalledLibrary>) -> HashMap<LibraryId, InstalledLibrary> {
        libs.into_iter().map(|l| (l.id.clone(), l)).collect()
    }

    #[test]
    fn converts_slash_delimited_pattern() {
        let re = php_regex_to_rust(MATH_RE).unwrap();
        assert!(re.is_match(r"a \(\pi\) b"));
        assert!(re.is_match(r"\[x\]"));
        assert!(re.is_match("$$x$$"));
        assert!(!re.is_match("plain $x$ text"));
    }

    #[test]
    fn converts_hash_delimiter_and_flags() {
        let re = php_regex_to_rust("#foo.bar#is").unwrap();
        assert!(re.is_match("xxFOO\nBARxx"));
        let re = php_regex_to_rust("/abc/i").unwrap();
        assert!(re.is_match("ABC"));
        assert!(php_regex_to_rust("/abc/u").unwrap().is_match("abc"));
        // pattern runs to the LAST delimiter
        let re = php_regex_to_rust("/a/b/").unwrap();
        assert!(re.is_match("a/b"));
    }

    #[test]
    fn skips_unknown_flag_and_invalid_regex() {
        assert!(php_regex_to_rust("/abc/A").is_none());
        assert!(php_regex_to_rust("/(unclosed/").is_none());
        assert!(php_regex_to_rust("").is_none());
        assert!(php_regex_to_rust("/abc").is_none());
    }

    #[test]
    fn matches_nested_string_values_only() {
        let v = view(vec![lib("H5P.MathDisplay", 1, 0, 5, Some(MATH_RE))]);
        let nested = json!({"a": [{"b": {"text": "<p>\\(\\pi\\)</p>"}}]});
        assert_eq!(find_matching_addons(&nested, &v).len(), 1);
        let none = json!({"text": "<p>plain</p>", "n": 5});
        assert!(find_matching_addons(&none, &v).is_empty());
        let key_only = json!({"\\(x\\)": "plain"});
        assert!(find_matching_addons(&key_only, &v).is_empty());
    }

    #[test]
    fn ignores_libs_without_regex_and_bad_regex() {
        let v = view(vec![
            lib("Plain", 1, 0, 0, None),
            lib("Bad", 1, 0, 0, Some("/(/")),
        ]);
        assert!(find_matching_addons(&json!({"t": "(("}), &v).is_empty());
    }

    #[test]
    fn uses_latest_version_only() {
        let v = view(vec![
            lib("H5P.MathDisplay", 1, 0, 5, Some(MATH_RE)),
            lib("H5P.MathDisplay", 1, 1, 0, Some(MATH_RE)),
        ]);
        let got = find_matching_addons(&json!({"t": "\\(x\\)"}), &v);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].major_version, got[0].minor_version), (1, 1));
    }

    #[test]
    fn skips_addon_already_listed_in_another_version() {
        let v = view(vec![
            lib("H5P.MathDisplay", 1, 0, 5, Some(MATH_RE)),
            lib("H5P.MathDisplay", 1, 1, 0, Some(MATH_RE)),
        ]);
        let params = json!({"t": "\\(x\\)"});
        let pinned = LibraryId::parse("H5P.MathDisplay 1.0").unwrap();
        assert!(find_missing_addons(&params, &v, [&pinned]).is_empty());
        let other = LibraryId::parse("H5P.Text 1.1").unwrap();
        assert_eq!(find_missing_addons(&params, &v, [&other]).len(), 1);
    }
}
