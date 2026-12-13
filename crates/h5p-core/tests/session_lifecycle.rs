use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn synthetic_workspace() -> Arc<WorkspaceManager> {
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
    Arc::new(WorkspaceManager::new(paths, manifest).expect("synthetic workspace init"))
}

#[tokio::test]
async fn close_session_waits_for_in_flight_save_lock() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let sid = doc.session_id.clone();

    let save_lock = ws.get_session(&sid).unwrap().read().save_lock.clone();
    let guard = save_lock.lock().await;

    let ws_close = ws.clone();
    let sid_close = sid.clone();
    let mut close_handle = tokio::spawn(async move { ws_close.close_session(&sid_close).await });

    // While save_lock is held, close_session must NOT complete.
    let timed = tokio::time::timeout(Duration::from_millis(80), &mut close_handle).await;
    assert!(
        timed.is_err(),
        "close_session must wait until save_lock is released"
    );
    assert!(ws.get_session(&sid).is_ok());

    // Once save_lock is released, close_session completes and removes the session.
    drop(guard);
    let res = tokio::time::timeout(Duration::from_secs(2), close_handle)
        .await
        .expect("close_session should finish promptly after lock release")
        .expect("task join");
    assert!(res.is_ok());
    assert!(ws.get_session(&sid).is_err());
}
