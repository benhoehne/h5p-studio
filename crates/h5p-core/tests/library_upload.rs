use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use h5p_core::package::{
    extract_h5p_package_with_limits, install_extracted_libraries, ExtractionLimits,
};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, H5pError, LibrarySet, WorkspaceManager};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const TEST_SECRET: &str = "wp16secret0123456789abcdef012345";
const TEST_HOST: &str = "127.0.0.1:49012";

fn synthetic_workspace_with_user_dir(user_dir: PathBuf) -> Arc<WorkspaceManager> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: Some(user_dir),
        mathjax_dir: None,
    };
    let manifest = CoreAssetManifest::embedded_v128().expect("manifest should parse");
    Arc::new(WorkspaceManager::new(paths, manifest).expect("synthetic workspace init"))
}

fn build_h5p_bytes(folder_name: &str, machine_name: &str, major: u32, minor: u32) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let h5p_json = json!({
            "title": "Uploaded Widget",
            "language": "en",
            "mainLibrary": machine_name,
            "embedTypes": ["iframe"],
            "preloadedDependencies": [
                { "machineName": machine_name, "majorVersion": major, "minorVersion": minor }
            ]
        });
        zip.start_file("h5p.json", opts).unwrap();
        zip.write_all(&serde_json::to_vec(&h5p_json).unwrap())
            .unwrap();
        zip.start_file("content/content.json", opts).unwrap();
        zip.write_all(br#"{"text":"Uploaded content"}"#).unwrap();
        zip.start_file("content/images/sample.txt", opts).unwrap();
        zip.write_all(b"media-bytes").unwrap();

        let lib_json = json!({
            "title": "Custom Uploaded Type",
            "machineName": machine_name,
            "majorVersion": major,
            "minorVersion": minor,
            "patchVersion": 1,
            "runnable": 1,
            "preloadedJs": [{ "path": "custom.js" }]
        });
        zip.start_file(format!("{folder_name}/library.json"), opts)
            .unwrap();
        zip.write_all(&serde_json::to_vec(&lib_json).unwrap())
            .unwrap();
        zip.start_file(format!("{folder_name}/custom.js"), opts)
            .unwrap();
        zip.write_all(b"window.CustomUploaded = {};").unwrap();
        zip.start_file(format!("{folder_name}/semantics.json"), opts)
            .unwrap();
        zip.write_all(br#"[{"name":"text","type":"text"}]"#)
            .unwrap();
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

fn multipart_h5p_body(boundary: &str, h5p_bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\n\
             Content-Disposition: form-data; name=\"h5p\"; filename=\"upload.h5p\"\r\n\
             Content-Type: application/zip\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(h5p_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

#[tokio::test]
async fn library_upload_installs_new_library_and_exposes_it_in_content_type_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let user_dir = tmp.path().join("user_libs");
    let ws = synthetic_workspace_with_user_dir(user_dir.clone());
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws.clone(), TEST_SECRET, TEST_HOST);

    let h5p_bytes = build_h5p_bytes("Test.Custom-1.0", "Test.Custom", 1, 0);
    let boundary = "----WP16UploadBoundary";
    let body = multipart_h5p_body(boundary, &h5p_bytes);

    let req = Request::builder()
        .method(Method::POST)
        .uri(format!(
            "/{TEST_SECRET}/h5p/ajax/{}?action=library-upload",
            doc.session_id
        ))
        .header(header::HOST, TEST_HOST)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();

    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let resp: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 2 * 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(resp["success"], json!(true));
    assert_eq!(resp["data"]["h5p"]["mainLibrary"], json!("Test.Custom"));
    assert_eq!(resp["data"]["content"]["text"], json!("Uploaded content"));
    assert!(resp["data"]["contentTypes"]["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["machineName"] == "Test.Custom"));
    assert!(user_dir.join("Test.Custom-1.0/library.json").is_file());

    let media_file = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir()
        .join("images/sample.txt");
    assert!(media_file.is_file());

    let cache_req = Request::builder()
        .method(Method::GET)
        .uri(format!(
            "/{TEST_SECRET}/h5p/ajax/{}?action=content-type-cache",
            doc.session_id
        ))
        .header(header::HOST, TEST_HOST)
        .body(Body::empty())
        .unwrap();
    let cache_res = app.oneshot(cache_req).await.unwrap();
    assert_eq!(cache_res.status(), StatusCode::OK);
    let cache_json: Value = serde_json::from_slice(
        &to_bytes(cache_res.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(cache_json["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["machineName"] == "Test.Custom"));
}

#[tokio::test]
async fn library_upload_rejects_mismatched_folder_name() {
    let tmp = tempfile::tempdir().unwrap();
    let user_dir = tmp.path().join("user_libs");
    let ws = synthetic_workspace_with_user_dir(user_dir.clone());
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    let h5p_bytes = build_h5p_bytes("Wrong.Folder-9.9", "Test.Custom", 1, 0);
    let boundary = "----WP16BadFolderBoundary";
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!(
            "/{TEST_SECRET}/h5p/ajax/{}?action=library-upload",
            doc.session_id
        ))
        .header(header::HOST, TEST_HOST)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(multipart_h5p_body(boundary, &h5p_bytes)))
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let resp: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(resp["success"], json!(false));
    assert!(!user_dir.join("Test.Custom-1.0").exists());
    assert!(!user_dir.join("Wrong.Folder-9.9").exists());
}

#[test]
fn extraction_limits_reject_excess_entries_and_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let h5p_path = tmp.path().join("pkg.h5p");
    let h5p_bytes = build_h5p_bytes("Test.Custom-1.0", "Test.Custom", 1, 0);
    fs::write(&h5p_path, h5p_bytes).unwrap();

    let work_entries = tmp.path().join("w_entries");
    let err = extract_h5p_package_with_limits(
        &h5p_path,
        &work_entries,
        ExtractionLimits {
            max_entries: 2,
            max_file_bytes: 1024 * 1024,
            max_total_bytes: 10 * 1024 * 1024,
        },
    )
    .err()
    .expect("must reject archive over entry limit");
    assert!(matches!(err, H5pError::InvalidPackage(_)) && err.to_string().contains('2'));

    let work_bytes = tmp.path().join("w_bytes");
    let err = extract_h5p_package_with_limits(
        &h5p_path,
        &work_bytes,
        ExtractionLimits {
            max_entries: 100,
            max_file_bytes: 1024 * 1024,
            max_total_bytes: 20,
        },
    )
    .err()
    .expect("must reject archive over total byte limit");
    assert!(matches!(err, H5pError::InvalidPackage(_)) && err.to_string().contains("20"));
}

#[test]
fn failed_install_leaves_no_visible_library_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let staged = tmp.path().join("embedded_libs");
    let lib_dir = staged.join("Test.Broken-1.0");
    fs::create_dir_all(&lib_dir).unwrap();
    fs::write(
        lib_dir.join("library.json"),
        serde_json::to_vec(&json!({
            "title": "Broken",
            "machineName": "Test.Broken",
            "majorVersion": 1,
            "minorVersion": 0,
            "patchVersion": 0,
            "runnable": 1
        }))
        .unwrap(),
    )
    .unwrap();

    let bad_user_dir = tmp.path().join("not_a_dir");
    File::create(&bad_user_dir).unwrap();

    let res = install_extracted_libraries(&staged, &bad_user_dir, &HashMap::new());
    assert!(res.is_err());
    assert!(!bad_user_dir.join("Test.Broken-1.0").exists());
}

#[tokio::test]
async fn offline_hub_actions_return_clear_json_error() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = synthetic_workspace_with_user_dir(tmp.path().join("user_libs"));
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    for action in ["library-install", "get-content"] {
        let req = Request::builder()
            .method(Method::POST)
            .uri(format!(
                "/{TEST_SECRET}/h5p/ajax/{}?action={action}",
                doc.session_id
            ))
            .header(header::HOST, TEST_HOST)
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 64 * 1024).await.unwrap()).unwrap();
        assert_eq!(body["success"], json!(false));
        assert_eq!(body["errorCode"], json!("OFFLINE_MODE"));
        assert!(body["message"]
            .as_str()
            .unwrap()
            .to_ascii_lowercase()
            .contains("offline"));
    }
}

/// Builds a library-only `.h5p` (no `h5p.json`, no `content/`), as served by some
/// custom Hubs (e.g. Catharsis-style servers) for `GET /content-types/<machineName>`.
fn build_library_only_h5p_bytes(folder_name: &str, machine_name: &str) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let lib_json = json!({
            "title": "Library Only Type",
            "machineName": machine_name,
            "majorVersion": 1,
            "minorVersion": 0,
            "patchVersion": 3,
            "runnable": 1,
            "preloadedJs": [{ "path": "lib.js" }]
        });
        zip.start_file(format!("{folder_name}/library.json"), opts)
            .unwrap();
        zip.write_all(&serde_json::to_vec(&lib_json).unwrap())
            .unwrap();
        zip.start_file(format!("{folder_name}/lib.js"), opts)
            .unwrap();
        zip.write_all(b"window.LibOnly = {};").unwrap();
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

#[test]
fn hub_install_accepts_library_only_package_without_h5p_json() {
    let tmp = tempfile::tempdir().unwrap();
    let user_dir = tmp.path().join("user_libs");
    let ws = synthetic_workspace_with_user_dir(user_dir.clone());

    let pkg = tmp.path().join("libonly.h5p");
    fs::write(
        &pkg,
        build_library_only_h5p_bytes("Test.LibOnly-1.0", "Test.LibOnly"),
    )
    .unwrap();

    let installed = ws
        .install_libraries_from_h5p_file(&pkg)
        .expect("library-only package should install");
    assert!(installed
        .iter()
        .any(|id| id.machine_name == "Test.LibOnly" && id.major_version == 1));
    assert!(user_dir.join("Test.LibOnly-1.0/library.json").is_file());
}

#[test]
fn hub_install_rejects_package_without_any_library() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = synthetic_workspace_with_user_dir(tmp.path().join("user_libs"));

    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        zip.start_file("readme.txt", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"nothing here").unwrap();
        zip.finish().unwrap();
    }
    let pkg = tmp.path().join("empty.h5p");
    fs::write(&pkg, cursor.into_inner()).unwrap();

    let err = ws
        .install_libraries_from_h5p_file(&pkg)
        .expect_err("package without libraries must be rejected");
    assert!(
        err.to_string().contains("no H5P libraries"),
        "unexpected error: {err}"
    );
}
