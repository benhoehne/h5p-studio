use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;

const SECRET: &str = "mathjaxsecret0123456789abcdef012";
const HOST: &str = "127.0.0.1:43211";

fn data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn workspace(libs: &str, with_mathjax: bool) -> Arc<WorkspaceManager> {
    let root = data();
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("mathjax-libs").join(libs)),
        user_libraries_dir: None,
        mathjax_dir: with_mathjax.then(|| root.join("mathjax")),
    };
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    Arc::new(WorkspaceManager::new(paths, manifest).unwrap())
}

/// Writes a minimal package; `with_math` adds H5P.MathDisplay as a preloaded dependency.
fn write_pkg(path: &Path, with_math: bool) {
    let mut deps = vec![json!({"machineName":"Test.Main","majorVersion":1,"minorVersion":0})];
    if with_math {
        deps.push(json!({"machineName":"H5P.MathDisplay","majorVersion":1,"minorVersion":0}));
    }
    let h5p = json!({
        "title": "Math", "language": "en", "mainLibrary": "Test.Main",
        "embedTypes": ["iframe"], "preloadedDependencies": deps
    });
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts = SimpleFileOptions::default();
    zip.start_file("h5p.json", opts).unwrap();
    zip.write_all(&serde_json::to_vec(&h5p).unwrap()).unwrap();
    zip.start_file("content/content.json", opts).unwrap();
    zip.write_all(br#"{"text":"$x^2$"}"#).unwrap();
    zip.finish().unwrap();
}

async fn get(app: &axum::Router, uri: String) -> (StatusCode, axum::http::HeaderMap, String) {
    let req = Request::builder()
        .uri(uri)
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

/// Returns (router, player html) for a package opened against the given library fixture set.
async fn player(libs: &str, with_math: bool, with_mathjax: bool) -> (axum::Router, String) {
    let ws = workspace(libs, with_mathjax);
    let tmp = tempfile::tempdir().unwrap();
    let pkg = tmp.path().join("m.h5p");
    write_pkg(&pkg, with_math);
    let doc = ws.open_h5p(&pkg, LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, SECRET, HOST);
    let (status, _, html) = get(&app, format!("/{SECRET}/view/player/{}", doc.session_id)).await;
    assert_eq!(status, StatusCode::OK);
    (app, html)
}

fn integration(html: &str) -> Value {
    let start = html.find("window.H5PIntegration=").unwrap() + "window.H5PIntegration=".len();
    let end = start + html[start..].find(";</script>").unwrap();
    serde_json::from_str(&html[start..end]).unwrap()
}

#[tokio::test]
async fn legacy_math_display_gets_local_mathjax_library_config() {
    let (app, html) = player("legacy", true, true).await;
    let cfg = &integration(&html)["libraryConfig"]["H5P.MathDisplay"]["renderer"]["mathjax"];
    let src = format!("/{SECRET}/h5p/mathjax/MathJax.js");
    assert_eq!(cfg["src"], json!(src));
    assert_eq!(
        cfg["config"],
        json!({
            "extensions": ["tex2jax.js"],
            "showMathMenu": false,
            "jax": ["input/TeX", "output/CommonHTML"],
            "tex2jax": { "ignoreClass": "ckeditor" },
            "messageStyle": "none"
        })
    );

    let (status, headers, body) = get(&app, src).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("window.MathJax"));
    assert_eq!(
        headers.get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=86400, immutable"
    );
}

#[tokio::test]
async fn dist_style_math_display_gets_no_library_config() {
    let (_app, html) = player("dist", true, true).await;
    assert!(integration(&html).get("libraryConfig").is_none());
}

#[tokio::test]
async fn without_mathjax_dir_there_is_no_library_config_and_route_404s() {
    let (app, html) = player("legacy", true, false).await;
    assert!(integration(&html).get("libraryConfig").is_none());
    let (status, _, _) = get(&app, format!("/{SECRET}/h5p/mathjax/MathJax.js")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn mathjax_route_rejects_path_traversal() {
    let (app, _) = player("legacy", true, true).await;
    for p in [
        "../libraries/Test.Main-1.0/library.json",
        "..%2Flibraries%2FTest.Main-1.0%2Flibrary.json",
        "%2e%2e/libraries/Test.Main-1.0/library.json",
    ] {
        let (status, _, body) = get(&app, format!("/{SECRET}/h5p/mathjax/{p}")).await;
        assert_ne!(status, StatusCode::OK, "{p}");
        assert!(!body.contains("Test Main"), "{p}");
    }
}

#[tokio::test]
async fn content_without_math_display_gets_no_library_config() {
    let (_app, html) = player("legacy", false, true).await;
    assert!(integration(&html).get("libraryConfig").is_none());
}
