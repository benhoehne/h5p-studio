//! H5P "addon" libraries (library.json `addTo.content.types[].text.regex`), e.g. H5P.MathDisplay,
//! must be pulled in automatically when content text matches, like H5PCore does on Drupal/Moodle.
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;

const SECRET: &str = "addonsecret0123456789abcdef01234";
const HOST: &str = "127.0.0.1:43212";

fn workspace(libs: &str, with_mathjax: bool) -> Arc<WorkspaceManager> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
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

/// Package whose h5p.json optionally lists MathDisplay (as exported by Drupal/Moodle).
fn write_pkg(path: &Path, list_math: bool, content: &str) {
    let mut deps = vec![json!({"machineName":"Test.Main","majorVersion":1,"minorVersion":0})];
    if list_math {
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
    zip.write_all(content.as_bytes()).unwrap();
    zip.finish().unwrap();
}

fn payload(params: Value) -> SavePayload {
    SavePayload {
        main_library: "Test.Main 1.0".into(),
        params,
        metadata: json!({"title": "Math"}),
    }
}

fn dep_names(ws: &WorkspaceManager, sid: &str) -> Vec<String> {
    let arc = ws.get_session(sid).unwrap();
    let s = arc.read();
    s.h5p_json
        .preloaded_dependencies
        .iter()
        .map(|d| d.machine_name.clone())
        .collect()
}

#[test]
fn editor_sync_adds_math_display_when_params_contain_latex() {
    for libs in ["legacy-addon", "dist-addon"] {
        let ws = workspace(libs, false);
        let tmp = tempfile::tempdir().unwrap();
        let pkg = tmp.path().join("a.h5p");
        write_pkg(&pkg, false, r#"{"text":"plain"}"#);
        let doc = ws.open_h5p(&pkg, LibrarySet::V128).unwrap();

        ws.apply_editor_state(
            &doc.session_id,
            payload(json!({"text": "<p>\\(\\pi\\)</p>"})),
        )
        .unwrap();
        assert!(dep_names(&ws, &doc.session_id).contains(&"H5P.MathDisplay".to_string()));

        ws.apply_editor_state(&doc.session_id, payload(json!({"text": "<p>no math</p>"})))
            .unwrap();
        assert!(!dep_names(&ws, &doc.session_id).contains(&"H5P.MathDisplay".to_string()));
    }
}

#[tokio::test]
async fn drupal_package_keeps_math_display_after_sync_and_in_saved_zip() {
    let ws = workspace("legacy-addon", false);
    let tmp = tempfile::tempdir().unwrap();
    let pkg = tmp.path().join("drupal.h5p");
    write_pkg(&pkg, true, r#"{"text":"<p>\\[x^2\\]</p>"}"#);
    let doc = ws.open_h5p(&pkg, LibrarySet::V128).unwrap();
    assert!(dep_names(&ws, &doc.session_id).contains(&"H5P.MathDisplay".to_string()));

    let params: Value = serde_json::from_str(r#"{"text":"<p>\\[x^2\\]</p>"}"#).unwrap();
    ws.apply_editor_state(&doc.session_id, payload(params.clone()))
        .unwrap();
    assert!(dep_names(&ws, &doc.session_id).contains(&"H5P.MathDisplay".to_string()));

    let target = tmp.path().join("saved.h5p");
    ws.save_session(&doc.session_id, payload(params), Some(target.clone()))
        .await
        .unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&target).unwrap()).unwrap();
    let names: Vec<String> = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().to_string())
        .collect();
    assert!(
        names.iter().any(|n| n.starts_with("H5P.MathDisplay-1.0/")),
        "{names:?}"
    );
    let mut h5p = String::new();
    zip.by_name("h5p.json")
        .unwrap()
        .read_to_string(&mut h5p)
        .unwrap();
    assert!(h5p.contains("H5P.MathDisplay"));
}

async fn player_html(ws: Arc<WorkspaceManager>, sid: &str) -> String {
    let app = h5p_core::server::build_router(ws, SECRET, HOST);
    let req = Request::builder()
        .uri(format!("/{SECRET}/view/player/{sid}"))
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    String::from_utf8_lossy(&to_bytes(res.into_body(), usize::MAX).await.unwrap()).into_owned()
}

#[tokio::test]
async fn player_loads_addon_even_if_not_listed_and_configures_legacy_mathjax() {
    let ws = workspace("legacy-addon", true);
    let tmp = tempfile::tempdir().unwrap();
    let pkg = tmp.path().join("p.h5p");
    write_pkg(&pkg, false, r#"{"text":"<p>\\(\\pi\\)</p>"}"#);
    let doc = ws.open_h5p(&pkg, LibrarySet::V128).unwrap();
    let html = player_html(ws, &doc.session_id).await;
    assert!(
        html.contains("H5P.MathDisplay-1.0/scripts/mathdisplay.js"),
        "{html}"
    );
    assert!(html.contains("libraryConfig"));
    assert!(html.contains("/h5p/mathjax/MathJax.js"));
}

#[tokio::test]
async fn player_skips_addon_without_matching_text() {
    let ws = workspace("legacy-addon", true);
    let tmp = tempfile::tempdir().unwrap();
    let pkg = tmp.path().join("p.h5p");
    write_pkg(&pkg, false, r#"{"text":"<p>plain</p>"}"#);
    let doc = ws.open_h5p(&pkg, LibrarySet::V128).unwrap();
    let html = player_html(ws, &doc.session_id).await;
    assert!(!html.contains("mathdisplay.js"));
    assert!(!html.contains("libraryConfig"));
}

/// Which of two equally specific CSS rules wins depends on the load order, so the player must
/// load libraries in the order of h5p.json, on every request.
#[tokio::test]
async fn player_loads_libraries_in_package_order_on_every_request() {
    let listed = [
        "Test.Mike",
        "Test.Alpha",
        "Test.Zulu",
        "Test.Echo",
        "Test.Bravo",
    ];
    let tmp = tempfile::tempdir().unwrap();
    let pkg = tmp.path().join("order.h5p");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&pkg).unwrap());
    let opts = SimpleFileOptions::default();
    let deps: Vec<Value> = listed
        .iter()
        .map(|n| json!({"machineName": n, "majorVersion": 1, "minorVersion": 0}))
        .collect();
    let h5p = json!({
        "title": "Order", "language": "en", "mainLibrary": "Test.Bravo",
        "embedTypes": ["iframe"], "preloadedDependencies": deps
    });
    zip.start_file("h5p.json", opts).unwrap();
    zip.write_all(h5p.to_string().as_bytes()).unwrap();
    zip.start_file("content/content.json", opts).unwrap();
    zip.write_all(b"{}").unwrap();
    for name in listed {
        let meta = json!({
            "title": name, "machineName": name, "majorVersion": 1, "minorVersion": 0,
            "patchVersion": 0, "runnable": 1, "preloadedCss": [{"path": "order.css"}]
        });
        zip.start_file(format!("{name}-1.0/library.json"), opts)
            .unwrap();
        zip.write_all(meta.to_string().as_bytes()).unwrap();
        zip.start_file(format!("{name}-1.0/order.css"), opts)
            .unwrap();
        zip.write_all(b"/* */").unwrap();
    }
    zip.finish().unwrap();

    let ws = workspace("legacy-addon", false);
    let doc = ws.open_h5p(&pkg, LibrarySet::V128).unwrap();
    for run in 0..10 {
        let html = player_html(ws.clone(), &doc.session_id).await;
        let mut found: Vec<(usize, &str)> = listed
            .iter()
            .map(|n| (html.find(&format!("{n}-1.0/order.css")).expect(n), *n))
            .collect();
        found.sort();
        let order: Vec<&str> = found.into_iter().map(|(_, n)| n).collect();
        assert_eq!(order, listed, "request {run}");
    }
}
