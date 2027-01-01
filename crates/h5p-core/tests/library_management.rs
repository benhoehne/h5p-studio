use h5p_core::{CoreAssetManifest, H5pAssetPaths, InstallOutcome, LibrarySet, WorkspaceManager};
use serde_json::json;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn synthetic_workspace(user_dir: PathBuf) -> Arc<WorkspaceManager> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: Some(user_dir),
        mathjax_dir: None,
    };
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    let ws = WorkspaceManager::new(paths, manifest).unwrap();
    ws.set_install_approver(Arc::new(|_| Box::pin(async { true })));
    Arc::new(ws)
}

fn write_pkg_with_libs(path: &std::path::Path, libs: &[(&str, &str, u32, u32, u32)]) {
    let file = File::create(path).unwrap();
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let first = libs[0];
    let h5p_json = json!({
        "title": "Lib Mgmt Test",
        "language": "en",
        "mainLibrary": first.1,
        "embedTypes": ["iframe"],
        "preloadedDependencies": [
            { "machineName": first.1, "majorVersion": first.2, "minorVersion": first.3 }
        ]
    });
    zip.start_file("h5p.json", opts).unwrap();
    zip.write_all(&serde_json::to_vec(&h5p_json).unwrap())
        .unwrap();
    zip.start_file("content/content.json", opts).unwrap();
    zip.write_all(br#"{"text":"hi"}"#).unwrap();

    for (folder, machine, major, minor, patch) in libs {
        let lib_json = json!({
            "title": format!("{machine} Title"),
            "machineName": machine,
            "majorVersion": major,
            "minorVersion": minor,
            "patchVersion": patch,
            "runnable": 1
        });
        zip.start_file(format!("{folder}/library.json"), opts)
            .unwrap();
        zip.write_all(&serde_json::to_vec(&lib_json).unwrap())
            .unwrap();
    }
    zip.finish().unwrap();
}

#[tokio::test]
async fn inspect_install_list_and_delete_user_libraries() {
    let tmp = tempfile::tempdir().unwrap();
    let user_dir = tmp.path().join("user_libs");
    let ws = synthetic_workspace(user_dir.clone());

    // Package embeds 1 brand-new library and 1 higher-patch override of Test.Main 1.1 (bundled is patch 0)
    let pkg = tmp.path().join("with_updates.h5p");
    write_pkg_with_libs(
        &pkg,
        &[
            ("Test.Main-1.1", "Test.Main", 1, 1, 9),
            ("Test.BrandNew-1.0", "Test.BrandNew", 1, 0, 2),
        ],
    );

    let doc = ws.open_h5p(&pkg, LibrarySet::V128).unwrap();
    let candidates = ws
        .document_install_request(&doc.session_id)
        .unwrap()
        .libraries;
    assert_eq!(candidates.len(), 2);

    let brand_new = candidates
        .iter()
        .find(|c| c.machine_name == "Test.BrandNew")
        .unwrap();
    assert_eq!(brand_new.replaces_patch, None);
    assert_eq!(brand_new.patch_version, 2);

    let upgraded = candidates
        .iter()
        .find(|c| c.machine_name == "Test.Main")
        .unwrap();
    assert_eq!(upgraded.replaces_patch, Some(0));
    assert_eq!(upgraded.patch_version, 9);

    // Install embedded libraries into user overlay
    let outcome = ws
        .install_document_libraries(&doc.session_id, true)
        .await
        .unwrap();
    assert!(matches!(outcome, InstallOutcome::Installed(ids) if ids.len() == 2));

    // After installing, inspecting again reports 0 pending updates
    assert!(ws
        .document_install_request(&doc.session_id)
        .unwrap()
        .libraries
        .is_empty());

    // list_installed_libraries marks them as user-installed
    let listed = ws.list_installed_libraries();
    let bn_info = listed
        .iter()
        .find(|l| l.folder_name == "Test.BrandNew-1.0")
        .unwrap();
    assert!(bn_info.is_user_installed);
    let dep_info = listed
        .iter()
        .find(|l| l.folder_name == "Test.Dep-1.1")
        .unwrap();
    assert!(!dep_info.is_user_installed);

    // Deleting a bundled-only library or path traversal fails
    assert!(ws.delete_user_library("Test.Dep-1.1").is_err());
    assert!(ws.delete_user_library("../escape").is_err());

    // Deleting user-installed library succeeds and removes it from store
    ws.delete_user_library("Test.BrandNew-1.0").unwrap();
    assert!(!user_dir.join("Test.BrandNew-1.0").exists());
    assert!(!ws
        .list_installed_libraries()
        .iter()
        .any(|l| l.folder_name == "Test.BrandNew-1.0"));
}
