//! Content, upload and library file paths must stay inside their directory (see
//! `h5p_core::paths::is_plain_relative_path`).

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;

const TEST_SECRET: &str = "paths00secret0123456789abcdef0123";
const TEST_HOST: &str = "127.0.0.1:46791";
const SECRET: &[u8] = b"not for export";

fn workspace(user_dir: &Path) -> Arc<WorkspaceManager> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: Some(user_dir.to_path_buf()),
        mathjax_dir: None,
    };
    Arc::new(WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap())
}

/// Writes the secret file and returns a path to it, relative to `base`, that the old check
/// (reject `..` only) accepted. On Windows that is the absolute path of a file outside `base`,
/// which `Path::join` resolves to itself. Elsewhere a drive-style path cannot leave `base`, so
/// the file is placed inside `base` under a `C:` folder to check that the path is rejected anyway.
fn plant_secret(base: &Path, outside: &Path) -> String {
    if cfg!(windows) {
        let file = outside.join("secret.txt");
        std::fs::write(&file, SECRET).unwrap();
        file.to_string_lossy().replace('\\', "/")
    } else {
        std::fs::create_dir_all(base.join("C:")).unwrap();
        std::fs::write(base.join("C:/secret.txt"), SECRET).unwrap();
        "C:/secret.txt".to_string()
    }
}

async fn get(app: &axum::Router, uri: &str) -> (StatusCode, Vec<u8>) {
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::HOST, TEST_HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, body.to_vec())
}

#[tokio::test]
async fn content_and_tmp_routes_serve_only_plain_relative_paths() {
    let user_dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let ws = workspace(user_dir.path());
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let sid = doc.session_id.clone();
    let (content_dir, tmp_dir) = {
        let s = ws.get_session(&sid).unwrap();
        let s = s.read();
        (s.content_dir(), s.tmp_dir())
    };
    std::fs::create_dir_all(content_dir.join("images")).unwrap();
    std::fs::write(content_dir.join("images/ok.png"), b"PNG").unwrap();
    let sneaky = plant_secret(&content_dir, outside.path());
    let sneaky_tmp = plant_secret(&tmp_dir, outside.path());
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    let (status, body) = get(
        &app,
        &format!("/{TEST_SECRET}/h5p/content/{sid}/images/ok.png"),
    )
    .await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, &b"PNG"[..]));

    for uri in [
        format!("/{TEST_SECRET}/h5p/content/{sid}/{sneaky}"),
        format!("/{TEST_SECRET}/h5p/tmp/{sid}/{sneaky_tmp}"),
        format!("/{TEST_SECRET}/h5p/content/{sid}/images%5Cok.png"),
        format!("/{TEST_SECRET}/h5p/content/{sid}/images/./ok.png"),
    ] {
        let (status, body) = get(&app, &uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_ne!(body, SECRET, "{uri}");
    }
}

#[test]
fn uploaded_file_paths_must_be_plain_relative() {
    let user_dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let ws = workspace(user_dir.path());
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp_dir = ws.get_session(&doc.session_id).unwrap().read().tmp_dir();
    let sneaky = plant_secret(&tmp_dir, outside.path());

    let save = |path: &str| {
        ws.apply_editor_state(
            &doc.session_id,
            SavePayload {
                main_library: "Test.Main 1.1".into(),
                params: json!({ "text": "x", "image": { "path": format!("{path}#tmp") } }),
                metadata: json!({ "title": "Paths" }),
            },
        )
    };
    let err = save(&sneaky).expect_err("an upload path that is not plain relative is refused");
    assert!(err.to_string().contains("unsafe"), "{err}");

    std::fs::create_dir_all(tmp_dir.join("images")).unwrap();
    std::fs::write(tmp_dir.join("images/ok.png"), b"PNG").unwrap();
    save("images/ok.png").expect("a plain upload path is promoted");
}

#[tokio::test]
async fn library_files_are_served_only_by_plain_relative_paths() {
    let user_dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let lib = user_dir.path().join("Test.Paths-1.0");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(
        lib.join("library.json"),
        serde_json::to_vec(&json!({
            "title": "Paths", "machineName": "Test.Paths",
            "majorVersion": 1, "minorVersion": 0, "patchVersion": 0, "runnable": 0,
            "preloadedJs": [{ "path": "ok.js" }]
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(lib.join("ok.js"), b"// ok").unwrap();
    let sneaky = plant_secret(&lib, outside.path());
    let ws = workspace(user_dir.path());
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let sid = doc.session_id.clone();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    let (status, _) = get(
        &app,
        &format!("/{TEST_SECRET}/h5p/libraries/{sid}/Test.Paths-1.0/ok.js"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for uri in [
        format!("/{TEST_SECRET}/h5p/libraries/{sid}/Test.Paths-1.0/{sneaky}"),
        format!("/{TEST_SECRET}/h5p/libraries/Test.Paths-1.0/{sneaky}"),
    ] {
        let (status, body) = get(&app, &uri).await;
        assert_ne!(status, StatusCode::OK, "{uri}");
        assert_ne!(body, SECRET, "{uri}");
    }
}
