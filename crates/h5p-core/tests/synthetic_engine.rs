use h5p_core::libraries::InstalledLibrary;
use h5p_core::package::extract_h5p_package;
use h5p_core::{
    CoreAssetManifest, H5pAssetPaths, H5pError, LibraryId, LibraryJson, LibrarySet, LibraryStore,
    SavePayload, WorkspaceManager,
};
use serde_json::json;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn synthetic_data_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn synthetic_paths(user_libraries_dir: Option<PathBuf>) -> H5pAssetPaths {
    let root = synthetic_data_root();
    assert!(
        root.join("core/js/h5p.js").is_file(),
        "synthetic core marker missing"
    );
    assert!(
        root.join("editor/scripts/h5peditor.js").is_file(),
        "synthetic editor marker missing"
    );
    H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir,
        mathjax_dir: None,
    }
}

fn synthetic_workspace(user_libraries_dir: Option<PathBuf>) -> WorkspaceManager {
    let paths = synthetic_paths(user_libraries_dir);
    let manifest = CoreAssetManifest::embedded_v128().expect("embedded manifest should parse");
    WorkspaceManager::new(paths, manifest).expect("synthetic workspace should initialize")
}

fn write_synthetic_h5p(path: &Path, title: &str, main_id: &LibraryId, content: &serde_json::Value) {
    let file = File::create(path).expect("create synthetic h5p");
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let h5p_json = json!({
        "title": title,
        "language": "en",
        "mainLibrary": main_id.machine_name,
        "embedTypes": ["iframe"],
        "preloadedDependencies": [
            {
                "machineName": main_id.machine_name,
                "majorVersion": main_id.major_version,
                "minorVersion": main_id.minor_version
            }
        ]
    });

    zip.start_file("h5p.json", opts).unwrap();
    zip.write_all(&serde_json::to_vec_pretty(&h5p_json).unwrap())
        .unwrap();

    zip.start_file("content/content.json", opts).unwrap();
    zip.write_all(&serde_json::to_vec_pretty(content).unwrap())
        .unwrap();

    zip.finish().unwrap();
}

fn write_layer_library(root: &Path, id: &LibraryId, title: &str) -> InstalledLibrary {
    let dir = root.join(id.folder_name());
    fs::create_dir_all(&dir).unwrap();
    let lib_json = json!({
        "title": title,
        "machineName": id.machine_name,
        "majorVersion": id.major_version,
        "minorVersion": id.minor_version,
        "patchVersion": 0,
        "runnable": 0,
        "preloadedJs": [{ "path": "lib.js" }]
    });
    fs::write(
        dir.join("library.json"),
        serde_json::to_vec_pretty(&lib_json).unwrap(),
    )
    .unwrap();
    fs::write(dir.join("lib.js"), format!("// {title}\n")).unwrap();
    let meta: LibraryJson = serde_json::from_value(lib_json).unwrap();
    InstalledLibrary {
        id: id.clone(),
        meta,
        dir,
    }
}

#[test]
fn synthetic_scan_counts_per_set() {
    let ws = synthetic_workspace(None);
    let libs = ws.libraries();
    assert!(libs.has_v128_overlay());
    assert_eq!(libs.count(LibrarySet::Classic), 3);
    assert_eq!(libs.count(LibrarySet::V128), 5);
}

#[test]
fn synthetic_layer_order_user_over_v128_over_classic_over_embedded() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("core/js")).unwrap();
    fs::create_dir_all(root.join("editor/scripts")).unwrap();
    fs::write(root.join("core/js/h5p.js"), b"").unwrap();
    fs::write(root.join("editor/scripts/h5peditor.js"), b"").unwrap();

    let classic_dir = root.join("libraries");
    let v128_dir = root.join("libraries-v128");
    let user_dir = root.join("user-libraries");
    let embedded_dir = root.join("embedded");
    fs::create_dir_all(&classic_dir).unwrap();
    fs::create_dir_all(&v128_dir).unwrap();
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&embedded_dir).unwrap();

    let shared_id = LibraryId::new("Test.Layer", 1, 0);
    let embedded_only_id = LibraryId::new("Test.EmbeddedOnly", 1, 0);

    let embedded_shared = write_layer_library(&embedded_dir, &shared_id, "From Embedded");
    let embedded_only = write_layer_library(&embedded_dir, &embedded_only_id, "Embedded Only");
    let mut embedded_map = HashMap::new();
    embedded_map.insert(shared_id.clone(), embedded_shared);
    embedded_map.insert(embedded_only_id.clone(), embedded_only);

    // Classic beats embedded; embedded-only resolves as fallback
    write_layer_library(&classic_dir, &shared_id, "From Classic");
    let paths_base = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: classic_dir.clone(),
        v128_libraries_dir: Some(v128_dir.clone()),
        user_libraries_dir: None,
        mathjax_dir: None,
    };
    let store_classic = LibraryStore::scan(&paths_base).unwrap();
    let view = store_classic.merged_view(LibrarySet::Classic, Some(&embedded_map));
    assert_eq!(
        LibraryStore::resolve(&view, &shared_id).unwrap().meta.title,
        "From Classic"
    );
    assert_eq!(
        LibraryStore::resolve(&view, &embedded_only_id)
            .unwrap()
            .meta
            .title,
        "Embedded Only"
    );

    // v128 beats classic in V128 mode, not in Classic mode
    write_layer_library(&v128_dir, &shared_id, "From V128");
    let store_v128 = LibraryStore::scan(&paths_base).unwrap();
    let view_v128 = store_v128.merged_view(LibrarySet::V128, Some(&embedded_map));
    assert_eq!(
        LibraryStore::resolve(&view_v128, &shared_id)
            .unwrap()
            .meta
            .title,
        "From V128"
    );
    let view_classic = store_v128.merged_view(LibrarySet::Classic, Some(&embedded_map));
    assert_eq!(
        LibraryStore::resolve(&view_classic, &shared_id)
            .unwrap()
            .meta
            .title,
        "From Classic"
    );

    // User overlay beats v128, classic, and embedded
    write_layer_library(&user_dir, &shared_id, "From User");
    let paths_all = H5pAssetPaths {
        user_libraries_dir: Some(user_dir),
        mathjax_dir: None,
        ..paths_base
    };
    let store_all = LibraryStore::scan(&paths_all).unwrap();
    let view_all_v128 = store_all.merged_view(LibrarySet::V128, Some(&embedded_map));
    assert_eq!(
        LibraryStore::resolve(&view_all_v128, &shared_id)
            .unwrap()
            .meta
            .title,
        "From User"
    );
    let view_all_classic = store_all.merged_view(LibrarySet::Classic, Some(&embedded_map));
    assert_eq!(
        LibraryStore::resolve(&view_all_classic, &shared_id)
            .unwrap()
            .meta
            .title,
        "From User"
    );
}

#[test]
fn synthetic_version_resolution_exact_and_minor_fallback() {
    let ws = synthetic_workspace(None);
    let libs = ws.libraries();
    let v128_view = libs.merged_view(LibrarySet::V128, None);
    let classic_view = libs.merged_view(LibrarySet::Classic, None);

    assert_eq!(
        LibraryStore::resolve(&v128_view, &LibraryId::new("Test.Main", 1, 0))
            .unwrap()
            .id,
        LibraryId::new("Test.Main", 1, 0)
    );
    assert_eq!(
        LibraryStore::resolve(&v128_view, &LibraryId::new("Test.Main", 1, 1))
            .unwrap()
            .id,
        LibraryId::new("Test.Main", 1, 1)
    );
    // Missing minor falls back to highest minor of the same major (current behavior, see R3)
    assert_eq!(
        LibraryStore::resolve(&v128_view, &LibraryId::new("Test.Main", 1, 99))
            .unwrap()
            .id,
        LibraryId::new("Test.Main", 1, 1)
    );
    assert_eq!(
        LibraryStore::resolve(&classic_view, &LibraryId::new("Test.Main", 1, 99))
            .unwrap()
            .id,
        LibraryId::new("Test.Main", 1, 0)
    );
    assert!(LibraryStore::resolve(&v128_view, &LibraryId::new("Test.Main", 2, 0)).is_none());
}

#[test]
fn synthetic_dependencies_ordered_before_dependents() {
    let ws = synthetic_workspace(None);
    let libs = ws.libraries();
    let view = libs.merged_view(LibrarySet::V128, None);

    let main_11 = LibraryId::new("Test.Main", 1, 1);
    let dep_11 = LibraryId::new("Test.Dep", 1, 1);
    let editor_10 = LibraryId::new("Test.Editor", 1, 0);

    let (player_deps, player_missing) =
        LibraryStore::collect_dependencies(&view, &[main_11.clone()], false, false);
    assert!(player_missing.is_empty());
    let player_ids: Vec<LibraryId> = player_deps.iter().map(|l| l.id.clone()).collect();
    assert_eq!(player_ids, vec![dep_11.clone(), main_11.clone()]);

    let (editor_deps, editor_missing) =
        LibraryStore::collect_dependencies(&view, &[main_11.clone()], true, false);
    assert!(editor_missing.is_empty());
    let editor_ids: Vec<LibraryId> = editor_deps.iter().map(|l| l.id.clone()).collect();
    let pos_dep = editor_ids.iter().position(|id| id == &dep_11).unwrap();
    let pos_editor = editor_ids.iter().position(|id| id == &editor_10).unwrap();
    let pos_main = editor_ids.iter().position(|id| id == &main_11).unwrap();
    assert!(pos_dep < pos_main);
    assert!(pos_editor < pos_main);
}

#[test]
fn synthetic_zip_slip_archive_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let bad_zip_path = tmp.path().join("evil.h5p");
    {
        let f = File::create(&bad_zip_path).unwrap();
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file("../evil.txt", opts).unwrap();
        zip.write_all(b"pwned").unwrap();
        zip.finish().unwrap();
    }

    let work_dir = tmp.path().join("work");
    let err = extract_h5p_package(&bad_zip_path, &work_dir)
        .err()
        .expect("zip-slip archive must fail extraction");
    assert!(
        matches!(err, H5pError::UnsafeArchivePath(_)),
        "expected UnsafeArchivePath, got {err:?}"
    );
}

#[tokio::test]
async fn synthetic_create_apply_save_reopen_round_trip() {
    let ws = synthetic_workspace(None);
    let tmp = tempfile::tempdir().unwrap();

    // Helper-created .h5p opens cleanly
    let seed_path = tmp.path().join("seed.h5p");
    write_synthetic_h5p(
        &seed_path,
        "Seed Doc",
        &LibraryId::new("Test.Main", 1, 0),
        &json!({ "text": "Seed" }),
    );
    let opened_seed = ws.open_h5p(&seed_path, LibrarySet::Classic).unwrap();
    assert_eq!(opened_seed.title, "Seed Doc");
    assert_eq!(opened_seed.main_library.as_deref(), Some("Test.Main 1.0"));

    // Create -> apply_editor_state -> save_session -> re-open
    let created = ws.create_new(LibrarySet::V128).unwrap();
    let expected_content = json!({ "text": "Saved synthetic content" });
    let payload = SavePayload {
        main_library: "Test.Main 1.1".into(),
        params: expected_content.clone(),
        metadata: json!({
            "title": "Synthetic Round Trip",
            "defaultLanguage": "en",
            "license": "MIT"
        }),
    };

    let applied = ws
        .apply_editor_state(&created.session_id, payload.clone())
        .unwrap();
    assert_eq!(applied.main_library.as_deref(), Some("Test.Main 1.1"));
    assert_eq!(applied.title, "Synthetic Round Trip");

    let saved_path = tmp.path().join("roundtrip.h5p");
    let saved = ws
        .save_session(&created.session_id, payload, Some(saved_path.clone()))
        .await
        .unwrap();
    assert!(!saved.dirty);
    assert!(saved_path.is_file());

    let reopened = ws.open_h5p(&saved_path, LibrarySet::V128).unwrap();
    assert_eq!(reopened.main_library.as_deref(), Some("Test.Main 1.1"));
    assert_eq!(reopened.title, "Synthetic Round Trip");

    let reopened_session = ws.get_session(&reopened.session_id).unwrap();
    let reopened_content = reopened_session.read().content_json.clone();
    assert_eq!(reopened_content, expected_content);
}

#[tokio::test]
async fn client_log_route_accepts_valid_and_rejects_oversized_payloads() {
    use axum::body::Body;
    use axum::http::{header, Method, Request, StatusCode};
    use std::sync::Arc;
    use tower::ServiceExt;

    let ws = Arc::new(synthetic_workspace(None));
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let secret = "testsecret0123456789abcdef012345";
    let host = "127.0.0.1:43210";
    let app = h5p_core::server::build_router(ws, secret, host);

    let ok_body = serde_json::to_vec(&json!({
        "source": "player",
        "message": "ReferenceError: boom",
        "url": "http://127.0.0.1:43210/test/view/player/test",
        "line": 42
    }))
    .unwrap();
    let ok_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/{secret}/h5p/client-log/{}", doc.session_id))
        .header(header::HOST, host)
        .header("content-type", "application/json")
        .body(Body::from(ok_body))
        .unwrap();
    let ok_res = app.clone().oneshot(ok_req).await.unwrap();
    assert_eq!(ok_res.status(), StatusCode::NO_CONTENT);

    // Body exceeding the 8 KB limit must be rejected
    let big_msg = "x".repeat(9 * 1024);
    let big_body = serde_json::to_vec(&json!({
        "source": "editor",
        "message": big_msg,
        "url": "http://127.0.0.1:43210/test/view/editor/test",
        "line": 1
    }))
    .unwrap();
    let big_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/{secret}/h5p/client-log/{}", doc.session_id))
        .header(header::HOST, host)
        .header("content-type", "application/json")
        .body(Body::from(big_body))
        .unwrap();
    let big_res = app.oneshot(big_req).await.unwrap();
    assert_eq!(big_res.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn player_and_editor_pages_include_client_error_reporter() {
    use axum::body::{to_bytes, Body};
    use axum::http::{header, Method, Request, StatusCode};
    use std::sync::Arc;
    use tower::ServiceExt;

    let ws = Arc::new(synthetic_workspace(None));
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    ws.apply_editor_state(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({ "text": "Hello" }),
            metadata: json!({ "title": "Reporter Check" }),
        },
    )
    .unwrap();
    let secret = "testsecret0123456789abcdef012345";
    let host = "127.0.0.1:43210";
    let app = h5p_core::server::build_router(ws, secret, host);

    let player_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/{secret}/view/player/{}", doc.session_id))
        .header(header::HOST, host)
        .body(Body::empty())
        .unwrap();
    let player_res = app.clone().oneshot(player_req).await.unwrap();
    assert_eq!(player_res.status(), StatusCode::OK);
    let player_html = String::from_utf8(
        to_bytes(player_res.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let expected_endpoint = format!("/{secret}/h5p/client-log/{}", doc.session_id);
    assert!(player_html.contains(&expected_endpoint));
    assert!(player_html.contains("unhandledrejection"));
    assert!(player_html.contains("keepalive:true"));

    let editor_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/{secret}/view/editor/{}", doc.session_id))
        .header(header::HOST, host)
        .body(Body::empty())
        .unwrap();
    let editor_res = app.oneshot(editor_req).await.unwrap();
    assert_eq!(editor_res.status(), StatusCode::OK);
    let editor_html = String::from_utf8(
        to_bytes(editor_res.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(editor_html.contains(&expected_endpoint));
    assert!(editor_html.contains("unhandledrejection"));
    assert!(editor_html.contains("keepalive:true"));
    assert!(editor_html.contains("reportInnerError"));
    // The H5P editor frame gets a history entry with its URL, so WebKit sends a Referer from it
    // (YouTube embeds need one, issue #11).
    assert!(editor_html.contains(
        "innerWin.history.replaceState(innerWin.history.state, '', innerWin.location.href);"
    ));
    assert!(player_html.contains("externalDispatcher"));
    assert!(player_html.contains("h5p-xapi-event"));
}

#[test]
fn discover_and_scan_succeed_with_v128_libraries_only() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("assets/h5p");
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    h5p_core::package::copy_dir_recursive(&src.join("core"), &root.join("core")).unwrap();
    h5p_core::package::copy_dir_recursive(&src.join("editor"), &root.join("editor")).unwrap();
    h5p_core::package::copy_dir_recursive(
        &src.join("libraries-v128"),
        &root.join("libraries-v128"),
    )
    .unwrap();
    assert!(!root.join("libraries").exists());

    let discovered = H5pAssetPaths::discover(&[root], None).expect("v128-only discover");
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    let ws = WorkspaceManager::new(discovered, manifest).expect("v128-only workspace");
    assert!(ws.libraries().has_v128_overlay());
    assert!(ws.libraries().count(LibrarySet::V128) >= 2);
}
