//! Opening and uploading a package that has no `content/content.json`.
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zip::write::SimpleFileOptions;

fn workspace(tmp: &Path) -> Arc<WorkspaceManager> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: Some(tmp.join("user")),
        mathjax_dir: None,
    };
    let ws = WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap();
    ws.set_install_approver(Arc::new(|_| Box::pin(async { true })));
    Arc::new(ws)
}

fn package_without_content(path: &Path) {
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    let options = SimpleFileOptions::default();
    for (name, body) in [
        (
            "h5p.json",
            r#"{"title":"T","language":"en","mainLibrary":"Test.Main","embedTypes":["iframe"],
                "preloadedDependencies":[{"machineName":"Test.Main","majorVersion":1,"minorVersion":1}]}"#,
        ),
        (
            "Test.New-1.0/library.json",
            r#"{"title":"New","machineName":"Test.New","majorVersion":1,"minorVersion":0,"patchVersion":0}"#,
        ),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn a_package_without_content_is_not_opened() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let file = tmp.path().join("in.h5p");
    package_without_content(&file);
    let error = ws.open_h5p(&file, LibrarySet::V128).unwrap_err();
    assert!(error.to_string().contains("Missing content/content.json"));
}

#[tokio::test]
async fn an_upload_without_content_is_refused_and_installs_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let file = tmp.path().join("in.h5p");
    package_without_content(&file);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let error = ws
        .install_uploaded_h5p(&doc.session_id, &file)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Missing content/content.json"));
    let installed = fs::read_dir(tmp.path().join("user")).map_or(0, |dir| dir.count());
    assert_eq!(installed, 0);
}
