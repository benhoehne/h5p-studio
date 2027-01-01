use axum::extract::{Form, Path as AxumPath};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect};
use axum::routing::{get, post};
use axum::{Json, Router};
use h5p_core::{
    normalize_hub_base_url, start_server, CoreAssetManifest, H5pAssetPaths, LibrarySet,
    WorkspaceManager, OFFICIAL_HUB_URL,
};
use serde::Deserialize;
use serde_json::json;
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
    let ws = WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap();
    ws.set_install_approver(Arc::new(|_| Box::pin(async { true })));
    Arc::new(ws)
}

fn build_pkg(folder: &str, machine: &str) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut buf);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let h5p = json!({
        "title": "Hub Pkg", "language": "en", "mainLibrary": machine, "embedTypes": ["iframe"],
        "preloadedDependencies": [{ "machineName": machine, "majorVersion": "1", "minorVersion": "0" }]
    });
    zip.start_file("h5p.json", opts).unwrap();
    zip.write_all(&serde_json::to_vec(&h5p).unwrap()).unwrap();
    zip.start_file("content/content.json", opts).unwrap();
    zip.write_all(b"{}").unwrap();
    let lib = json!({
        "title": "Catharsis Widget", "machineName": machine,
        "majorVersion": "1", "minorVersion": "0", "patchVersion": "3", "runnable": "1"
    });
    zip.start_file(format!("{folder}/library.json"), opts)
        .unwrap();
    zip.write_all(&serde_json::to_vec(&lib).unwrap()).unwrap();
    zip.finish().unwrap();
    buf.into_inner()
}

#[derive(Deserialize)]
struct UuidForm {
    uuid: Option<String>,
}

#[test]
fn hub_url_normalization_supports_official_catharsis_and_offline() {
    assert_eq!(normalize_hub_base_url("").unwrap(), None);
    assert_eq!(normalize_hub_base_url("   ").unwrap(), None);
    assert_eq!(
        normalize_hub_base_url("https://hub-api.h5p.org/v1/")
            .unwrap()
            .as_deref(),
        Some(OFFICIAL_HUB_URL)
    );
    assert_eq!(
        normalize_hub_base_url("https://catharsis.example.org/content-types/")
            .unwrap()
            .as_deref(),
        Some("https://catharsis.example.org")
    );
    assert!(normalize_hub_base_url("ftp://evil.example.org").is_err());
    assert!(normalize_hub_base_url("not a url").is_err());
}

#[tokio::test]
async fn catharsis_hub_registry_merge_and_live_install_with_redirect() {
    let pkg = Arc::new(build_pkg(
        "Test.CatharsisWidget-1.0",
        "Test.CatharsisWidget",
    ));
    let pkg_origin = pkg.clone();
    let mock = Router::new()
        .route(
            "/sites",
            post(|| async { Json(json!({ "uuid": "11111111-2222-4333-8444-555555555555" })) }),
        )
        .route(
            "/content-types",
            post(|Form(f): Form<UuidForm>| async move {
                let ok = f
                    .uuid
                    .as_deref()
                    .and_then(|u| uuid::Uuid::parse_str(u).ok())
                    .is_some();
                if !ok {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({ "error": "Missing UUID" })),
                    )
                        .into_response();
                }
                Json(json!({ "contentTypes": [{
                "id": "Test.CatharsisWidget",
                "version": { "major": 1, "minor": 0, "patch": 3 },
                "coreApiVersionNeeded": { "major": 1, "minor": 28 },
                "title": "Catharsis Widget", "summary": "Served by Catharsis", "owner": "SNORDIAN"
            }]}))
            .into_response()
            }),
        )
        .route(
            "/content-types/{m}",
            get(|AxumPath(m): AxumPath<String>| async move {
                Redirect::temporary(&format!("/origin/{m}"))
            }),
        )
        .route(
            "/origin/Test.CatharsisWidget",
            get(move || {
                let b = pkg_origin.clone();
                async move { (StatusCode::OK, (*b).clone()) }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock).await;
    });

    let tmp = tempfile::tempdir().unwrap();
    let user_dir = tmp.path().join("user_libs");
    let cache_path = tmp.path().join("hub-cache.json");
    let ws = synthetic_workspace(user_dir.clone());
    ws.set_hub_config(Some(&format!("http://{addr}/content-types/")), None)
        .unwrap();
    ws.set_hub_cache_path(cache_path.clone());

    let (uuid, count) = ws.refresh_hub_registry().await.unwrap();
    assert!(uuid::Uuid::parse_str(&uuid).is_ok());
    assert_eq!(count, 1);
    assert!(
        cache_path.is_file(),
        "hub-cache.json should be persisted on disk"
    );

    // Second workspace loads the cached catalog instantaneously from disk without hitting the network!
    let ws2 = synthetic_workspace(user_dir.clone());
    ws2.set_hub_config(Some(&format!("http://{addr}/content-types/")), None)
        .unwrap();
    ws2.set_hub_cache_path(cache_path);
    assert!(ws2.hub_cache_is_fresh());
    assert_eq!(ws2.hub_cached_content_types().len(), 1);

    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let srv = start_server(ws.clone()).await.unwrap();
    let http = reqwest::Client::new();

    let before: serde_json::Value = http
        .get(format!(
            "{}/h5p/ajax/{}?action=content-type-cache",
            srv.base_url, doc.session_id
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ct = before["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["machineName"] == "Test.CatharsisWidget")
        .unwrap();
    assert_eq!(ct["installed"], false);
    assert_eq!(ct["canInstall"], true);

    let inst: serde_json::Value = http
        .post(format!(
            "{}/h5p/ajax/{}?action=library-install&id=Test.CatharsisWidget",
            srv.base_url, doc.session_id
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(inst["success"], true);
    assert!(user_dir
        .join("Test.CatharsisWidget-1.0/library.json")
        .is_file());
    let after = inst["data"]["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["machineName"] == "Test.CatharsisWidget")
        .unwrap();
    assert_eq!(after["installed"], true);
    assert_eq!(after["isUpToDate"], true);
    assert_eq!(after["canInstall"], false);
}

#[tokio::test]
async fn zero_bundled_libraries_workspace_auto_fetches_hub_on_first_cache_request() {
    let tmp = tempfile::tempdir().unwrap();
    let assets_root = tmp.path().join("assets");
    std::fs::create_dir_all(assets_root.join("core/js")).unwrap();
    std::fs::create_dir_all(assets_root.join("editor/scripts")).unwrap();
    std::fs::write(assets_root.join("core/js/h5p.js"), "// core").unwrap();
    std::fs::write(assets_root.join("editor/scripts/h5peditor.js"), "// editor").unwrap();
    let user_dir = tmp.path().join("user_libs");

    // Discover succeeds with NO libraries/ or libraries-v128/ directory at all.
    let paths = H5pAssetPaths::discover(std::slice::from_ref(&assets_root), Some(user_dir.clone()))
        .expect("discover must succeed with core/ and editor/ only");
    assert!(paths.v128_libraries_dir.is_none());

    let ws = Arc::new(
        WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap(),
    );
    assert_eq!(ws.libraries().count(LibrarySet::V128), 0);

    let mock = Router::new()
        .route(
            "/sites",
            post(|| async { Json(json!({ "uuid": "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee" })) }),
        )
        .route(
            "/content-types",
            post(|| async {
                Json(json!({ "contentTypes": [{
                    "id": "H5P.FirstLoadExample",
                    "version": { "major": 1, "minor": 2, "patch": 0 },
                    "coreApiVersionNeeded": { "major": 1, "minor": 28 },
                    "title": "First Load Example"
                }]}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock).await;
    });

    // Configure Hub URL without manually calling refresh_hub_registry().
    ws.set_hub_config(Some(&format!("http://{addr}")), None)
        .unwrap();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let srv = start_server(ws.clone()).await.unwrap();

    // First GET ?action=content-type-cache auto-fetches from the Hub!
    let cache: serde_json::Value = reqwest::Client::new()
        .get(format!(
            "{}/h5p/ajax/{}?action=content-type-cache",
            srv.base_url, doc.session_id
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let libs = cache["libraries"].as_array().unwrap();
    assert_eq!(libs.len(), 1);
    assert_eq!(libs[0]["machineName"], "H5P.FirstLoadExample");
    assert_eq!(libs[0]["installed"], false);
    assert_eq!(libs[0]["canInstall"], true);
}

#[tokio::test]
async fn existing_document_content_type_cache_does_not_block_on_slow_hub() {
    // Mock Hub that sleeps 5 seconds on /content-types.
    let slow_hub = Router::new().route(
        "/content-types",
        post(|| async {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            Json(json!({ "contentTypes": [] }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, slow_hub).await;
    });

    let tmp = tempfile::tempdir().unwrap();
    let pkg_path = tmp.path().join("doc.h5p");
    std::fs::write(
        &pkg_path,
        build_pkg("Test.CatharsisWidget-1.0", "Test.CatharsisWidget"),
    )
    .unwrap();

    let ws = synthetic_workspace(tmp.path().join("user_libs"));
    ws.set_hub_config(Some(&format!("http://{addr}")), None)
        .unwrap();
    let doc = ws.open_h5p(&pkg_path, LibrarySet::V128).unwrap();
    let srv = start_server(ws.clone()).await.unwrap();

    let t0 = std::time::Instant::now();
    let resp = reqwest::Client::new()
        .get(format!(
            "{}/h5p/ajax/{}?action=content-type-cache",
            srv.base_url, doc.session_id
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(1),
        "Existing document must not block on slow remote Hub (took {:?})",
        t0.elapsed()
    );
}
