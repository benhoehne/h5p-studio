use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::task::JoinSet;
use tower::ServiceExt;

const TEST_SECRET: &str = "wp13secret0123456789abcdef012345";
const TEST_HOST: &str = "127.0.0.1:46789";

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
async fn twenty_concurrent_library_file_requests_all_return_200() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    let mut tasks = JoinSet::new();
    for i in 0..20 {
        let app_clone = app.clone();
        let uri = if i % 2 == 0 {
            format!(
                "/{TEST_SECRET}/h5p/libraries/{}/Test.Main-1.1/main.js",
                doc.session_id
            )
        } else {
            format!(
                "/{TEST_SECRET}/h5p/libraries/{}/Test.Dep-1.1/dep.js",
                doc.session_id
            )
        };
        tasks.spawn(async move {
            let req = Request::builder()
                .method(Method::GET)
                .uri(&uri)
                .header(header::HOST, TEST_HOST)
                .body(Body::empty())
                .unwrap();
            let res = app_clone.oneshot(req).await.unwrap();
            res.status()
        });
    }

    let mut count = 0;
    while let Some(res) = tasks.join_next().await {
        assert_eq!(res.unwrap(), StatusCode::OK);
        count += 1;
    }
    assert_eq!(count, 20);
}

#[tokio::test]
async fn streaming_upload_of_50mb_file_succeeds_with_exact_length() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws.clone(), TEST_SECRET, TEST_HOST);

    let payload_len: usize = 50 * 1024 * 1024;
    let boundary = "----H5PStudioUploadBoundaryWP13";
    let prefix = format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"field\"\r\n\r\n\
         {{\"type\":\"video\"}}\r\n\
         --{boundary}\r\n\
         Content-Disposition: form-data; name=\"file\"; filename=\"sample.mp4\"\r\n\
         Content-Type: video/mp4\r\n\r\n"
    );
    let suffix = format!("\r\n--{boundary}--\r\n");

    let mut body = Vec::with_capacity(prefix.len() + payload_len + suffix.len());
    body.extend_from_slice(prefix.as_bytes());
    body.resize(prefix.len() + payload_len, b'A');
    body.extend_from_slice(suffix.as_bytes());

    let req = Request::builder()
        .method(Method::POST)
        .uri(format!(
            "/{TEST_SECRET}/h5p/ajax/{}?action=files",
            doc.session_id
        ))
        .header(header::HOST, TEST_HOST)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let resp_bytes = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    let resp_json: Value = serde_json::from_slice(&resp_bytes).unwrap();
    let rel_tmp = resp_json
        .get("path")
        .and_then(|v| v.as_str())
        .expect("upload response must include path");
    let rel = rel_tmp
        .strip_suffix("#tmp")
        .expect("upload path must end with #tmp");

    let stored_path = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .tmp_dir()
        .join(rel);
    let meta = std::fs::metadata(&stored_path).expect("uploaded file must exist on disk");
    assert_eq!(meta.len(), payload_len as u64);
}

#[test]
fn prepared_library_views_are_shared_without_cloning() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let expected_v128 = ws.libraries().prepared_view(LibrarySet::V128);
    let session_view = Arc::clone(&ws.get_session(&doc.session_id).unwrap().read().library_view);
    assert!(Arc::ptr_eq(&expected_v128, &session_view));

    ws.set_library_set(&doc.session_id, LibrarySet::Classic)
        .unwrap();
    let expected_classic = ws.libraries().prepared_view(LibrarySet::Classic);
    let updated_view = Arc::clone(&ws.get_session(&doc.session_id).unwrap().read().library_view);
    assert!(Arc::ptr_eq(&expected_classic, &updated_view));
}
