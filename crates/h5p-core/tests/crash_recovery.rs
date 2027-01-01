use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::json;
use std::fs;
use std::path::PathBuf;

fn test_assets() -> (H5pAssetPaths, CoreAssetManifest) {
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
    (paths, manifest)
}

#[tokio::test]
async fn crashed_dirty_session_is_listed_and_recovers_content_and_source_path() {
    let tmp = tempfile::tempdir().unwrap();
    let ws_root = tmp.path().join("workspaces");
    let pkg_path = tmp.path().join("original.h5p");

    // 1. Create and save an initial .h5p package
    {
        let (assets, manifest) = test_assets();
        let ws = WorkspaceManager::with_workspaces_root(assets, manifest, ws_root.clone()).unwrap();
        let doc = ws.create_new(LibrarySet::V128).unwrap();
        ws.save_session(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({ "text": "Initial version" }),
                metadata: json!({ "title": "My Lesson" }),
            },
            Some(pkg_path.clone()),
        )
        .await
        .unwrap();
        ws.close_session(&doc.session_id).await.unwrap();
    }

    // 2. Re-open, apply unsaved edits, and drop manager WITHOUT calling close_session (simulating crash)
    let crashed_id = {
        let (assets, manifest) = test_assets();
        let ws = WorkspaceManager::with_workspaces_root(assets, manifest, ws_root.clone()).unwrap();
        let doc = ws.open_h5p(&pkg_path, LibrarySet::V128).unwrap();
        ws.apply_editor_state(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({ "text": "Unsaved crash recovery edit" }),
                metadata: json!({ "title": "My Lesson Edited" }),
            },
        )
        .unwrap();
        doc.session_id
    };

    // 3. New WorkspaceManager on the same root discovers 1 recoverable document and recovers it
    let (assets, manifest) = test_assets();
    let ws2 = WorkspaceManager::with_workspaces_root(assets, manifest, ws_root.clone()).unwrap();
    let recoverable = ws2.scan_and_prune_recoverable().unwrap();
    assert_eq!(recoverable.len(), 1);
    assert_eq!(recoverable[0].id, crashed_id);
    assert_eq!(recoverable[0].title, "My Lesson Edited");
    assert_eq!(
        recoverable[0].source_path.as_deref(),
        Some(pkg_path.to_string_lossy().as_ref())
    );

    let recovered = ws2.recover_session(&crashed_id).unwrap();
    assert!(recovered.dirty);
    assert_eq!(
        recovered.source_path.as_deref(),
        Some(pkg_path.to_string_lossy().as_ref())
    );
    let content = ws2
        .get_session(&recovered.session_id)
        .unwrap()
        .read()
        .content_json
        .clone();
    assert_eq!(content, json!({ "text": "Unsaved crash recovery edit" }));

    // Explicitly closing removes the workspace folder completely
    ws2.close_session(&recovered.session_id).await.unwrap();
    assert!(!ws_root.join(&crashed_id).exists());
}

#[tokio::test]
async fn closed_session_leaves_no_folder_and_corrupt_or_clean_orphans_are_pruned() {
    let tmp = tempfile::tempdir().unwrap();
    let ws_root = tmp.path().join("workspaces");

    let (assets, manifest) = test_assets();
    let ws = WorkspaceManager::with_workspaces_root(assets, manifest, ws_root.clone()).unwrap();

    let closed_doc = ws.create_new(LibrarySet::V128).unwrap();
    let closed_dir = ws_root.join(&closed_doc.session_id);
    assert!(closed_dir.is_dir());
    ws.close_session(&closed_doc.session_id).await.unwrap();
    assert!(
        !closed_dir.exists(),
        "closed session must remove its folder"
    );

    // Create a clean (dirty: false) orphan and a folder with no session.json
    let clean_doc = ws.create_new(LibrarySet::V128).unwrap();
    let clean_dir = ws_root.join(&clean_doc.session_id);
    let orphan_no_meta = ws_root.join("6f1c1f3e-9a0b-4d8e-8a57-3f1f4f0d2b10");
    fs::create_dir_all(&orphan_no_meta).unwrap();
    drop(ws);

    let (assets2, manifest2) = test_assets();
    let ws2 = WorkspaceManager::with_workspaces_root(assets2, manifest2, ws_root.clone()).unwrap();
    let recoverable = ws2.scan_and_prune_recoverable().unwrap();
    assert!(recoverable.is_empty());
    assert!(!clean_dir.exists(), "clean orphan should be pruned");
    assert!(
        !orphan_no_meta.exists(),
        "folder without session.json should be pruned"
    );
}

#[test]
fn the_clean_up_leaves_folders_it_did_not_create() {
    let tmp = tempfile::tempdir().unwrap();
    let ws_root = tmp.path().join("workspaces");
    let (assets, manifest) = test_assets();
    let ws = WorkspaceManager::with_workspaces_root(assets, manifest, ws_root.clone()).unwrap();

    // Session folders are named by a lowercase, hyphenated UUID; these are not.
    let others = [
        "Holiday pictures",
        "6f1c1f3e9a0b4d8e8a573f1f4f0d2b10",
        "6F1C1F3E-9A0B-4D8E-8A57-3F1F4F0D2B10",
        "{6f1c1f3e-9a0b-4d8e-8a57-3f1f4f0d2b10}",
    ];
    for name in others {
        fs::create_dir_all(ws_root.join(name)).unwrap();
        fs::write(ws_root.join(name).join("keep.txt"), name).unwrap();
    }

    assert!(ws.scan_and_prune_recoverable().unwrap().is_empty());
    for name in others {
        assert!(ws_root.join(name).join("keep.txt").is_file(), "{name}");
    }
}
