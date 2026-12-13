use h5p_core::{
    CoreAssetManifest, H5pAssetPaths, H5pError, LibrarySet, SavePayload, WorkspaceManager,
};
use serde_json::json;
use std::fs;
use std::path::PathBuf;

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

#[tokio::test]
async fn missing_tmp_upload_fails_save_and_keeps_previous_file_intact() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("doc.h5p");
    let original_bytes = b"original-archive-bytes-do-not-overwrite";
    fs::write(&target, original_bytes).unwrap();

    let err = ws
        .save_session(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({
                    "image": { "path": "images/x.png#tmp" }
                }),
                metadata: json!({ "title": "Missing Upload" }),
            },
            Some(target.clone()),
        )
        .await
        .expect_err("missing #tmp upload must fail save");

    let msg = err.to_string();
    assert!(
        matches!(err, H5pError::SaveFailed(_)) && msg.contains("images/x.png"),
        "expected SaveFailed mentioning images/x.png, got: {msg}"
    );
    assert_eq!(fs::read(&target).unwrap(), original_bytes);
}

#[tokio::test]
async fn tmp_upload_already_in_content_dir_succeeds_on_save() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("already_promoted.h5p");

    let content_img = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir()
        .join("images/existing.png");
    fs::create_dir_all(content_img.parent().unwrap()).unwrap();
    fs::write(&content_img, b"fake-png-bytes").unwrap();

    let saved = ws
        .save_session(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({
                    "image": { "path": "images/existing.png#tmp" }
                }),
                metadata: json!({ "title": "Already Promoted" }),
            },
            Some(target.clone()),
        )
        .await
        .expect("already-promoted #tmp file should save cleanly");
    assert!(!saved.dirty);
    assert!(target.is_file());
}

#[tokio::test]
async fn missing_library_reference_fails_save_and_names_library() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("doc.h5p");
    let original_bytes = b"previous-saved-bytes";
    fs::write(&target, original_bytes).unwrap();

    let err = ws
        .save_session(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({
                    "sub": {
                        "library": "Test.Missing 1.0",
                        "params": { "text": "hello" }
                    }
                }),
                metadata: json!({ "title": "Missing Lib" }),
            },
            Some(target.clone()),
        )
        .await
        .expect_err("missing library reference must fail save");

    let msg = err.to_string();
    assert!(
        matches!(err, H5pError::LibraryNotFound(_)) && msg.contains("Test.Missing-1.0"),
        "expected LibraryNotFound containing Test.Missing-1.0, got: {msg}"
    );
    assert_eq!(fs::read(&target).unwrap(), original_bytes);
}

#[tokio::test]
async fn unsafe_tmp_path_with_parent_dir_fails_save() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("unsafe.h5p");

    let err = ws
        .save_session(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({
                    "image": { "path": "../escape.png#tmp" }
                }),
                metadata: json!({ "title": "Unsafe Path" }),
            },
            Some(target.clone()),
        )
        .await
        .expect_err(".. path in #tmp must fail save");
    assert!(matches!(err, H5pError::SaveFailed(_)));
    assert!(!target.exists());
}

#[tokio::test]
async fn library_field_without_params_does_not_fail_save() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("plain_text_library_field.h5p");

    let saved = ws
        .save_session(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({
                    "note": { "library": "Test.Missing 1.0" }
                }),
                metadata: json!({ "title": "Unrelated Library Field" }),
            },
            Some(target.clone()),
        )
        .await
        .expect("object with `library` but no `params` must not fail save");
    assert!(!saved.dirty);
    assert!(target.is_file());
}

#[tokio::test]
async fn save_to_existing_directory_fails_and_cleans_up_tmp_files() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let target_dir = tmp.path().join("existing_dir.h5p");
    fs::create_dir(&target_dir).unwrap();

    let err = ws
        .save_session(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({ "text": "hello" }),
                metadata: json!({ "title": "Dir Target" }),
            },
            Some(target_dir.clone()),
        )
        .await
        .expect_err("saving over an existing directory must fail");
    assert!(matches!(err, H5pError::Io(_)));

    let leftover_tmps: Vec<_> = fs::read_dir(tmp.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(
        leftover_tmps.is_empty(),
        "expected no leftover .tmp files, found: {leftover_tmps:?}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn unreadable_content_file_fails_save_on_unix() {
    use std::os::unix::fs::PermissionsExt;

    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("unreadable.h5p");
    let original_bytes = b"keep-me-intact";
    fs::write(&target, original_bytes).unwrap();

    let content_dir = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir();
    fs::create_dir_all(&content_dir).unwrap();
    let secret_file = content_dir.join("locked.txt");
    fs::write(&secret_file, b"secret").unwrap();
    fs::set_permissions(&secret_file, fs::Permissions::from_mode(0o000)).unwrap();

    // Skip when running as root (root bypasses 0o000 read permissions).
    if fs::File::open(&secret_file).is_ok() {
        let _ = fs::set_permissions(&secret_file, fs::Permissions::from_mode(0o644));
        return;
    }

    let res = ws
        .save_session(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({ "text": "hello" }),
                metadata: json!({ "title": "Unreadable File" }),
            },
            Some(target.clone()),
        )
        .await;

    let _ = fs::set_permissions(&secret_file, fs::Permissions::from_mode(0o644));

    let err = res.expect_err("unreadable content file must fail save");
    let msg = err.to_string();
    assert!(
        matches!(err, H5pError::SaveFailed(_)) && msg.contains("locked.txt"),
        "expected SaveFailed naming locked.txt, got: {msg}"
    );
    assert_eq!(fs::read(&target).unwrap(), original_bytes);
}
