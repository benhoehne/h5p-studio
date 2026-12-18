//! Saved `.h5p` packages must pass H5P's own package validator (`H5PValidator::isValidPackage` in
//! h5p-php-library), which Drupal, Moodle and WordPress run on upload (issue #7).
//!
//! - Every archive entry that contains a `/` is checked against the file extension whitelist, so a
//!   directory entry such as `H5P.Question-1.5/styles/` is rejected.
//! - Optional `h5p.json` properties are validated when present: an empty `authors` or `changes` list
//!   is read as one entry with missing `name`/`role` or `date`/`author`/`log`, and an empty string
//!   fails the property's regex. H5P's own export leaves such properties out.

use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

fn synthetic_workspace() -> WorkspaceManager {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: None,
        mathjax_dir: None,
    };
    let manifest = CoreAssetManifest::embedded_v128().expect("manifest should parse");
    WorkspaceManager::new(paths, manifest).expect("synthetic workspace init")
}

/// Creates a document with one media file in a subfolder and saves it with `metadata`.
async fn save_with_metadata(ws: &WorkspaceManager, metadata: Value, target: &Path) {
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let content_dir = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir();
    fs::create_dir_all(content_dir.join("images")).unwrap();
    fs::write(content_dir.join("images/photo.png"), b"PNGDATA").unwrap();

    ws.save_session(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({ "image": { "path": "images/photo.png" } }),
            metadata,
        },
        Some(target.to_path_buf()),
    )
    .await
    .expect("save should succeed");
}

fn read_package(path: &Path) -> (Vec<String>, Value) {
    let mut zip = ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let names = zip.file_names().map(str::to_string).collect();
    let mut raw = String::new();
    zip.by_name("h5p.json")
        .unwrap()
        .read_to_string(&mut raw)
        .unwrap();
    (names, serde_json::from_str(&raw).unwrap())
}

#[tokio::test]
async fn saved_package_has_no_directory_entries() {
    let ws = synthetic_workspace();
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("dirs.h5p");
    save_with_metadata(&ws, json!({ "title": "Dirs" }), &target).await;

    let (names, _) = read_package(&target);
    assert!(
        names.iter().any(|n| n == "content/images/photo.png"),
        "media file missing: {names:?}"
    );
    let dirs: Vec<_> = names.iter().filter(|n| n.ends_with('/')).collect();
    assert!(
        dirs.is_empty(),
        "H5P's validator rejects directory entries: {dirs:?}"
    );
}

#[tokio::test]
async fn saved_h5p_json_omits_empty_optional_metadata() {
    let ws = synthetic_workspace();
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("empty-meta.h5p");
    save_with_metadata(
        &ws,
        json!({
            "title": "Empty metadata",
            "license": "U",
            "authors": [],
            "changes": [],
            "source": "",
            "licenseVersion": "",
            "licenseExtras": "",
            "authorComments": "",
            "yearFrom": "",
            "yearTo": ""
        }),
        &target,
    )
    .await;

    let (_, h5p) = read_package(&target);
    for key in [
        "authors",
        "changes",
        "source",
        "licenseVersion",
        "licenseExtras",
        "authorComments",
        "yearFrom",
        "yearTo",
    ] {
        assert!(
            h5p.get(key).is_none(),
            "empty optional property {key} must be left out of h5p.json: {h5p:#}"
        );
    }
    assert_eq!(h5p["title"], "Empty metadata");
    assert_eq!(h5p["license"], "U");
    assert_eq!(h5p["mainLibrary"], "Test.Main");
    assert!(h5p["language"].is_string());
    assert!(h5p["embedTypes"].is_array());
    assert!(h5p["preloadedDependencies"].is_array());
}

#[tokio::test]
async fn saved_h5p_json_keeps_filled_authors_and_changes() {
    let ws = synthetic_workspace();
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("filled-meta.h5p");
    let authors = json!([{ "name": "Thomas", "role": "Author" }]);
    let changes = json!([{ "date": "17-12-26 19:30:00", "author": "Thomas", "log": "Erstellt" }]);
    save_with_metadata(
        &ws,
        json!({
            "title": "Filled metadata",
            "authors": authors,
            "changes": changes,
            "source": "https://www.leifiphysik.de",
            "licenseExtras": "Nur für den Unterricht"
        }),
        &target,
    )
    .await;

    let (_, h5p) = read_package(&target);
    assert_eq!(h5p["authors"], authors);
    assert_eq!(h5p["changes"], changes);
    assert_eq!(h5p["source"], "https://www.leifiphysik.de");
    assert_eq!(h5p["licenseExtras"], "Nur für den Unterricht");

    // The saved package opens again with the metadata intact.
    let reopened = ws.open_h5p(&target, LibrarySet::V128).unwrap();
    let session = ws.get_session(&reopened.session_id).unwrap();
    let h5p_json = session.read().h5p_json.clone();
    assert_eq!(h5p_json.authors, Some(authors));
    assert_eq!(h5p_json.changes, Some(changes));
}
