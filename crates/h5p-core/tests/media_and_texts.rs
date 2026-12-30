//! Uploading media and reading library texts through the editor's requests.

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;

const TEST_SECRET: &str = "media00secret0123456789abcdef0123";
const TEST_HOST: &str = "127.0.0.1:46793";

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

/// Installs a library with German and Portuguese texts.
fn add_library(user_dir: &Path) -> PathBuf {
    let lib = user_dir.join("Test.Texts-1.0");
    std::fs::create_dir_all(lib.join("language")).unwrap();
    let meta = json!({
        "title": "Texts", "machineName": "Test.Texts",
        "majorVersion": 1, "minorVersion": 0, "patchVersion": 0, "runnable": 1
    });
    std::fs::write(lib.join("library.json"), meta.to_string()).unwrap();
    for lang in ["de", "pt-br"] {
        let text = json!({ "semantics": [{ "label": lang }] }).to_string();
        std::fs::write(lib.join(format!("language/{lang}.json")), text).unwrap();
    }
    lib
}

async fn send(app: &axum::Router, req: Request<Body>) -> (StatusCode, Vec<u8>) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, body.to_vec())
}

async fn upload(
    app: &axum::Router,
    sid: &str,
    field_type: &str,
    name: &str,
    mime: &str,
) -> (StatusCode, Value) {
    let field = json!({ "name": "file", "type": field_type });
    let body = format!(
        "--XX\r\nContent-Disposition: form-data; name=\"field\"\r\n\r\n{field}\r\n\
         --XX\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
         Content-Type: {mime}\r\n\r\nDATA\r\n--XX--\r\n"
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/{TEST_SECRET}/h5p/ajax/{sid}?action=files"))
        .header(header::HOST, TEST_HOST)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=XX")
        .body(Body::from(body))
        .unwrap();
    let (status, body) = send(app, req).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn encode(raw: &str) -> String {
    raw.bytes().map(|b| format!("%{b:02X}")).collect()
}

/// The text the server returns for one language of the test library.
async fn translation(app: &axum::Router, sid: &str, lang: &str) -> Option<String> {
    let lang = encode(lang);
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!(
            "/{TEST_SECRET}/h5p/ajax/{sid}?action=translations&language={lang}"
        ))
        .header(header::HOST, TEST_HOST)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("libraries%5B%5D=Test.Texts%201.0"))
        .unwrap();
    let (status, body) = send(app, req).await;
    assert_eq!(status, StatusCode::OK);
    let body: Value = serde_json::from_slice(&body).unwrap();
    let text = body["data"]["Test.Texts 1.0"].as_str();
    text.map(str::to_string)
}

/// The details of the test library in one language.
async fn details(app: &axum::Router, sid: &str, lang: &str, default: &str) -> String {
    let (lang, default) = (encode(lang), encode(default));
    let req = Request::builder()
        .uri(format!(
            "/{TEST_SECRET}/h5p/ajax/{sid}?action=libraries&machineName=Test.Texts\
             &majorVersion=1&minorVersion=0&language={lang}&default-language={default}"
        ))
        .header(header::HOST, TEST_HOST)
        .body(Body::empty())
        .unwrap();
    let (status, body) = send(app, req).await;
    assert_eq!(status, StatusCode::OK);
    String::from_utf8(body).unwrap()
}

#[tokio::test]
async fn uploads_are_stored_by_media_type() {
    let user_dir = tempfile::tempdir().unwrap();
    let ws = workspace(user_dir.path());
    let sid = ws.create_new(LibrarySet::V128).unwrap().session_id;
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    for (field_type, name, mime, prefix) in [
        ("image", "a.png", "image/png", "images/image-"),
        ("audio", "a.mp3", "audio/mpeg", "audios/audio-"),
        ("video", "a.mp4", "video/mp4", "videos/video-"),
        ("file", "a.pdf", "application/pdf", "files/file-"),
        ("other", "a.vtt", "text/vtt", "files/file-"),
    ] {
        let (status, body) = upload(&app, &sid, field_type, name, mime).await;
        assert_eq!(status, StatusCode::OK, "{field_type}");
        let path = body["path"].as_str().unwrap();
        assert!(path.starts_with(prefix), "{path}");

        let stored = path.strip_suffix("#tmp").unwrap();
        let req = Request::builder()
            .uri(format!("/{TEST_SECRET}/h5p/tmp/{sid}/{stored}"))
            .header(header::HOST, TEST_HOST)
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, req).await, (StatusCode::OK, b"DATA".to_vec()));
    }
}

#[tokio::test]
async fn library_texts_are_found_by_language() {
    let user_dir = tempfile::tempdir().unwrap();
    add_library(user_dir.path());
    let ws = workspace(user_dir.path());
    let sid = ws.create_new(LibrarySet::V128).unwrap().session_id;
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    for (lang, found) in [("de", "de"), ("de-at", "de"), ("pt-br", "pt-br")] {
        let text = translation(&app, &sid, lang).await.unwrap();
        assert!(text.contains(&format!("\"{found}\"")), "{lang}: {text}");
    }
    assert_eq!(translation(&app, &sid, "xx").await, None);
    assert!(details(&app, &sid, "de", "pt-br").await.contains("pt-br"));
}
