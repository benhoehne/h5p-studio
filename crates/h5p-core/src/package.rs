use crate::error::{H5pError, Result};
use crate::libraries::{scan_dir, InstalledLibrary, LibraryStore};
use crate::types::{H5pJson, LibraryDependency, LibraryId};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub struct ExtractedPackage {
    pub h5p_json: H5pJson,
    pub content_json: Value,
    pub embedded_libraries: HashMap<LibraryId, InstalledLibrary>,
}

/// Safely extracts an `.h5p` ZIP archive into `work_dir` with zip-slip protection.
pub fn extract_h5p_package(archive_path: &Path, work_dir: &Path) -> Result<ExtractedPackage> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;

    let content_dir = work_dir.join("content");
    let embedded_libs_dir = work_dir.join("embedded_libs");
    fs::create_dir_all(&content_dir)?;
    fs::create_dir_all(&embedded_libs_dir)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err(H5pError::UnsafeArchivePath(PathBuf::from(entry.name())));
        };
        if rel_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir))
        {
            return Err(H5pError::UnsafeArchivePath(rel_path));
        }

        let target = if rel_path == Path::new("h5p.json") || rel_path.starts_with("content") {
            work_dir.join(&rel_path)
        } else {
            embedded_libs_dir.join(&rel_path)
        };

        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            io::copy(&mut entry, &mut out)?;
        }
    }

    let h5p_json_path = work_dir.join("h5p.json");
    if !h5p_json_path.is_file() {
        return Err(H5pError::InvalidPackage(
            "Missing h5p.json in archive".into(),
        ));
    }
    let h5p_json: H5pJson = serde_json::from_str(&fs::read_to_string(&h5p_json_path)?)?;

    let content_json_path = content_dir.join("content.json");
    let content_json: Value = if content_json_path.is_file() {
        serde_json::from_str(&fs::read_to_string(&content_json_path)?)?
    } else {
        Value::Object(serde_json::Map::new())
    };

    let embedded_libraries = scan_dir(&embedded_libs_dir).unwrap_or_default();

    Ok(ExtractedPackage {
        h5p_json,
        content_json,
        embedded_libraries,
    })
}

/// Recursively finds `"library": "H5P.Foo 1.2"` references inside `content.json`.
pub fn find_libraries_in_params(val: &Value, out: &mut HashSet<LibraryId>) {
    match val {
        Value::Object(map) => {
            if let Some(Value::String(s)) = map.get("library") {
                if let Some(id) = LibraryId::parse(s) {
                    out.insert(id);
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

/// Atomically writes a complete `.h5p` archive via temp file + `sync_all()` + `rename()`.
pub fn write_h5p_package_atomic(
    target_path: &Path,
    h5p_json: &H5pJson,
    content_dir: &Path,
    library_view: &HashMap<LibraryId, InstalledLibrary>,
    all_required_libs: &[InstalledLibrary],
) -> Result<()> {
    let parent = target_path
        .parent()
        .ok_or_else(|| H5pError::SaveFailed("Target path has no parent directory".into()))?;
    fs::create_dir_all(parent)?;

    let file_name = target_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("content.h5p");
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));

    let write_result = (|| -> Result<()> {
        let tmp_file = File::create(&tmp_path)?;
        let mut zip = ZipWriter::new(tmp_file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        zip.start_file("h5p.json", opts)?;
        zip.write_all(&serde_json::to_vec_pretty(h5p_json)?)?;

        if content_dir.is_dir() {
            add_dir_to_zip(&mut zip, content_dir, "content", opts)?;
        }

        let mut written_dirs = HashSet::new();
        for lib in all_required_libs {
            let folder = lib.id.folder_name();
            if written_dirs.insert(folder.clone()) {
                let resolved_dir = library_view
                    .get(&lib.id)
                    .map(|l| l.dir.as_path())
                    .unwrap_or(lib.dir.as_path());
                add_dir_to_zip(&mut zip, resolved_dir, &folder, opts)?;
            }
        }

        let file = zip.finish()?;
        file.sync_all()?;
        Ok(())
    })();

    match write_result {
        Ok(()) => {
            fs::rename(&tmp_path, target_path)?;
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
) -> Result<()> {
    for entry in WalkDir::new(src_dir).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if path == src_dir {
            continue;
        }
        let rel = path
            .strip_prefix(src_dir)
            .map_err(|e| H5pError::SaveFailed(e.to_string()))?;
        let name = rel.to_string_lossy().replace('\\', "/");
        if name.starts_with('.') || name.contains("/.") {
            continue;
        }
        let zip_path = format!("{zip_prefix}/{name}");
        if entry.file_type().is_dir() {
            zip.add_directory(zip_path, opts)?;
        } else if entry.file_type().is_file() {
            zip.start_file(zip_path, opts)?;
            let mut f = File::open(path)?;
            io::copy(&mut f, zip)?;
        }
    }
    Ok(())
}

pub fn resolve_package_libraries(
    main_lib: &LibraryId,
    params: &Value,
    view: &HashMap<LibraryId, InstalledLibrary>,
) -> (Vec<LibraryDependency>, Vec<InstalledLibrary>) {
    let mut param_libs = HashSet::new();
    find_libraries_in_params(params, &mut param_libs);
    let mut roots: Vec<LibraryId> = param_libs.into_iter().collect();
    roots.push(main_lib.clone());

    let preloaded = LibraryStore::collect_dependencies(view, &roots, false, false);
    let preloaded_deps = preloaded
        .iter()
        .map(|l| LibraryDependency::from_id(&l.id))
        .collect();
    let all_for_zip = LibraryStore::collect_dependencies(view, &roots, true, true);
    (preloaded_deps, all_for_zip)
}
