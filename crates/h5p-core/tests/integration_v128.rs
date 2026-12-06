use h5p_core::{
    CoreAssetManifest, H5pAssetPaths, LibraryId, LibrarySet, SavePayload, WorkspaceManager,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

#[test]
fn manifest_loads_core_128() {
    let m = CoreAssetManifest::embedded_v128().expect("manifest should parse");
    assert_eq!(m.core_api_major, 1);
    assert_eq!(m.core_api_minor, 28);
    assert!(m.core_styles.iter().any(|s| s == "styles/h5p-theme.css"));
    assert!(m
        .player_core_scripts
        .iter()
        .any(|s| s == "js/h5p-tooltip.js"));
    assert!(m.editor_styles.iter().any(|s| s == "libs/cropper.css"));
    assert!(!m.editor_scripts.iter().any(|s| s.starts_with("language/")));
    assert!(m
        .editor_host_scripts
        .iter()
        .any(|s| s == "scripts/h5peditor-editor.js"));
    assert!(!m
        .editor_host_scripts
        .iter()
        .any(|s| s == "scripts/h5peditor-init.js"));
}

#[test]
fn library_id_parses_both_formats() {
    let a = LibraryId::parse("H5P.GuessTheAnswer 1.5").unwrap();
    let b = LibraryId::parse("H5P.GuessTheAnswer-1.5").unwrap();
    assert_eq!(a, b);
    assert_eq!(a.folder_name(), "H5P.GuessTheAnswer-1.5");
    assert_eq!(a.ubername(), "H5P.GuessTheAnswer 1.5");
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn round_trip_real_v128_package_and_http_routes() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("h5p-core crate should live under crates/h5p-core")
        .to_path_buf();
    let assets_root = std::env::var("H5P_STUDIO_ASSETS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo_root.join("assets/h5p"));
    let fixture = repo_root.join("tests/fixtures/TEST_M01_Guess_1.h5p");

    let libraries_dir = assets_root.join("libraries");
    if !libraries_dir.is_dir() {
        panic!(
            "Missing H5P libraries directory at {} (run scripts/sync-libraries-classic.sh and scripts/sync-libraries-v128.sh or set H5P_STUDIO_ASSETS_DIR)",
            libraries_dir.display()
        );
    }
    if !assets_root.join("core/js/h5p.js").is_file()
        || !assets_root.join("editor/scripts/h5peditor.js").is_file()
    {
        panic!(
            "Missing H5P core/editor assets under {} (run scripts/fetch-h5p-core.sh or set H5P_STUDIO_ASSETS_DIR)",
            assets_root.display()
        );
    }
    if !fixture.is_file() {
        panic!(
            "Missing test fixture at {} (run scripts/sync-fixtures.sh)",
            fixture.display()
        );
    }

    let t0 = Instant::now();
    let paths = H5pAssetPaths::discover(&[assets_root], None).expect("assets discovered");
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    let ws = Arc::new(WorkspaceManager::new(paths, manifest).expect("workspace init"));
    let scan_ms = t0.elapsed().as_millis();
    println!(
        "Scanned v128={} classic={} libraries in {} ms",
        ws.libraries().count(LibrarySet::V128),
        ws.libraries().count(LibrarySet::Classic),
        scan_ms
    );
    assert!(ws.libraries().count(LibrarySet::V128) >= 150);
    assert!(ws.libraries().has_v128_overlay());

    // Open real Core 1.28 .h5p package
    let summary = ws
        .open_h5p(&fixture, LibrarySet::V128)
        .expect("open fixture");
    assert_eq!(
        summary.main_library.as_deref(),
        Some("H5P.GuessTheAnswer 1.5")
    );

    // Start embedded axum server & verify player + editor + AJAX endpoints over HTTP
    let server = h5p_core::start_server(ws.clone())
        .await
        .expect("server start");

    async fn http_get(addr: std::net::SocketAddr, path: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let host = format!("127.0.0.1:{}", addr.port());
        let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut buf = String::new();
        stream.read_to_string(&mut buf).await.unwrap();
        buf
    }

    let prefix = server.url_prefix();
    let player_res = http_get(
        server.addr,
        &format!("{prefix}/view/player/{}", summary.session_id),
    )
    .await;
    assert!(player_res.starts_with("HTTP/1.1 200 OK"));
    assert!(player_res.contains("h5p-theme.css"));
    assert!(player_res.contains("h5p-tooltip.js"));
    assert!(player_res.contains("H5P.GuessTheAnswer 1.5"));

    let editor_res = http_get(
        server.addr,
        &format!("{prefix}/view/editor/{}", summary.session_id),
    )
    .await;
    assert!(editor_res.starts_with("HTTP/1.1 200 OK"));
    assert!(editor_res.contains("cropper.css"));
    assert!(editor_res.contains("H5PEditor.Editor"));
    assert!(editor_res.contains("H5PEditor.getAjaxUrl"));

    let cache_res = http_get(
        server.addr,
        &format!(
            "{prefix}/h5p/ajax/{}?action=content-type-cache",
            summary.session_id
        ),
    )
    .await;
    assert!(cache_res.starts_with("HTTP/1.1 200 OK"));
    assert!(cache_res.contains("H5P.GuessTheAnswer"));

    let lib_res = http_get(
        server.addr,
        &format!(
            "{prefix}/h5p/ajax/{}?action=libraries&machineName=H5P.GuessTheAnswer&majorVersion=1&minorVersion=5&language=en",
            summary.session_id
        ),
    )
    .await;
    assert!(lib_res.starts_with("HTTP/1.1 200 OK"));
    assert!(lib_res.contains("semantics"));

    // Verify atomic save round-trip
    let tmp_out = tempfile::tempdir().unwrap();
    let saved_path = tmp_out.path().join("saved_test.h5p");
    let (params, metadata) = {
        let s_arc = ws.get_session(&summary.session_id).unwrap();
        let s = s_arc.read();
        (s.content_json.clone(), s.h5p_json.to_editor_metadata())
    };
    let saved_summary = ws
        .save_session(
            &summary.session_id,
            SavePayload {
                main_library: "H5P.GuessTheAnswer 1.5".into(),
                params,
                metadata,
            },
            Some(saved_path.clone()),
        )
        .await
        .expect("atomic save");
    assert!(!saved_summary.dirty);
    assert!(saved_path.is_file());

    // Re-open the saved .h5p to guarantee valid ZIP & dependencies
    let reopened = ws
        .open_h5p(&saved_path, LibrarySet::V128)
        .expect("reopen saved");
    assert_eq!(reopened.main_library, summary.main_library);
    assert_eq!(reopened.title, summary.title);
}
