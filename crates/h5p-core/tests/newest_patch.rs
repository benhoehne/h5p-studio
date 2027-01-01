//! Which patch version of a library an opened package uses when the same major.minor is installed.
use h5p_core::{
    CoreAssetManifest, H5pAssetPaths, InstallOutcome, LibraryId, LibrarySet, SavePayload,
    WorkspaceManager,
};
use serde_json::json;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zip::write::SimpleFileOptions;

fn library_json(patch: u32) -> String {
    json!({
        "title": "Patch", "machineName": "Test.Patch", "majorVersion": 1, "minorVersion": 6,
        "patchVersion": patch, "runnable": 1, "preloadedJs": [{ "path": "a.js" }]
    })
    .to_string()
}

fn workspace(tmp: &Path, installed_patch: u32) -> Arc<WorkspaceManager> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let user = tmp.join("user");
    let dir = user.join("Test.Patch-1.6");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("library.json"), library_json(installed_patch)).unwrap();
    fs::write(dir.join("a.js"), "installed").unwrap();
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: Some(user),
        mathjax_dir: None,
    };
    let ws = WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap();
    ws.set_install_approver(Arc::new(|_| Box::pin(async { true })));
    Arc::new(ws)
}

fn package(path: &Path, patch: u32) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let opts = SimpleFileOptions::default();
    let h5p = json!({
        "title": "Patch", "language": "en", "mainLibrary": "Test.Patch", "embedTypes": ["iframe"],
        "preloadedDependencies": [{ "machineName": "Test.Patch", "majorVersion": 1, "minorVersion": 6 }]
    });
    for (name, body) in [
        ("h5p.json", h5p.to_string()),
        ("content/content.json", "{}".to_string()),
        ("Test.Patch-1.6/library.json", library_json(patch)),
        ("Test.Patch-1.6/a.js", "packaged".to_string()),
    ] {
        zip.start_file(name, opts).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// (patch used by the open session, patch in the saved file, script in the saved file)
async fn used_and_saved(installed: u32, packaged: u32) -> (u32, u64, String) {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), installed);
    let pkg = tmp.path().join("in.h5p");
    package(&pkg, packaged);
    let doc = ws.open_h5p(&pkg, LibrarySet::V128).unwrap();
    let id = LibraryId::new("Test.Patch", 1, 6);
    let used = ws.get_session(&doc.session_id).unwrap().read().library_view[&id]
        .meta
        .patch_version;
    let out = tmp.path().join("out.h5p");
    let payload = SavePayload {
        main_library: "Test.Patch 1.6".into(),
        params: json!({}),
        metadata: json!({ "title": "Patch" }),
    };
    ws.save_session(&doc.session_id, payload, Some(out.clone()))
        .await
        .unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
    let mut read = |name: &str| {
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    let meta: serde_json::Value =
        serde_json::from_str(&read("Test.Patch-1.6/library.json")).unwrap();
    let script = read("Test.Patch-1.6/a.js");
    (used, meta["patchVersion"].as_u64().unwrap(), script)
}

#[tokio::test]
async fn newer_patch_in_the_package_is_not_downgraded() {
    assert_eq!(used_and_saved(66, 79).await, (79, 79, "packaged".into()));
}

#[tokio::test]
async fn newer_installed_patch_wins_over_the_package() {
    assert_eq!(used_and_saved(79, 66).await, (79, 79, "installed".into()));
}

#[tokio::test]
async fn installed_library_wins_when_the_patch_is_equal() {
    assert_eq!(used_and_saved(79, 79).await, (79, 79, "installed".into()));
}

fn installed_patch(ws: &WorkspaceManager) -> u32 {
    ws.libraries().prepared_view(LibrarySet::V128)[&LibraryId::new("Test.Patch", 1, 6)]
        .meta
        .patch_version
}

fn session_patch(ws: &WorkspaceManager, session_id: &str) -> u32 {
    ws.get_session(session_id).unwrap().read().library_view[&LibraryId::new("Test.Patch", 1, 6)]
        .meta
        .patch_version
}

/// "Keep in Document Only": the newer library serves this document and nothing else.
#[test]
fn newer_patch_in_the_package_stays_in_its_document() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), 66);
    let newer = tmp.path().join("newer.h5p");
    package(&newer, 79);
    let older = tmp.path().join("older.h5p");
    package(&older, 60);

    let doc = ws.open_h5p(&newer, LibrarySet::V128).unwrap();
    let other = ws.open_h5p(&older, LibrarySet::V128).unwrap();
    let blank = ws.create_new(LibrarySet::V128).unwrap();
    // A rescan (another library was installed or deleted) rebuilds every session's view.
    ws.rescan_libraries().unwrap();

    assert_eq!(session_patch(&ws, &doc.session_id), 79);
    assert_eq!(session_patch(&ws, &other.session_id), 66);
    assert_eq!(session_patch(&ws, &blank.session_id), 66);
    assert_eq!(installed_patch(&ws), 66);
    let on_disk = fs::read_to_string(tmp.path().join("user/Test.Patch-1.6/a.js")).unwrap();
    assert_eq!(on_disk, "installed");
    // The offer to install it is still made.
    let offered = ws
        .document_install_request(&doc.session_id)
        .unwrap()
        .libraries;
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].replaces_patch, Some(66));
}

#[tokio::test]
async fn installing_the_libraries_of_the_document_updates_every_session() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), 66);
    let newer = tmp.path().join("newer.h5p");
    package(&newer, 79);
    let doc = ws.open_h5p(&newer, LibrarySet::V128).unwrap();
    let blank = ws.create_new(LibrarySet::V128).unwrap();
    let outcome = ws
        .install_document_libraries(&doc.session_id, true)
        .await
        .unwrap();
    assert!(matches!(outcome, InstallOutcome::Installed(ids) if ids.len() == 1));
    assert_eq!(installed_patch(&ws), 79);
    assert_eq!(session_patch(&ws, &blank.session_id), 79);
}

/// An upload is compared with what is installed, not with what the open document brought along.
#[tokio::test]
async fn upload_installs_a_newer_library_the_document_already_carries() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), 66);
    let newer = tmp.path().join("newer.h5p");
    package(&newer, 79);
    let doc = ws.open_h5p(&newer, LibrarySet::V128).unwrap();
    let package = ws
        .install_uploaded_h5p(&doc.session_id, &newer)
        .await
        .unwrap();
    let installed = package.unwrap().installed;
    assert_eq!(installed, vec![LibraryId::new("Test.Patch", 1, 6)]);
    assert_eq!(installed_patch(&ws), 79);
}

#[tokio::test]
async fn upload_never_replaces_a_newer_installed_library() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), 79);
    let older = tmp.path().join("older.h5p");
    package(&older, 66);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let package = ws
        .install_uploaded_h5p(&doc.session_id, &older)
        .await
        .unwrap();
    let installed = package.unwrap().installed;
    assert!(installed.is_empty());
    assert_eq!(installed_patch(&ws), 79);
}
