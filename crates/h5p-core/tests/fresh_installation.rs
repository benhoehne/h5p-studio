//! What a new user does after installing the app: nothing is in the library folder, a new document is
//! made, its content type is installed, and a formula is typed (issues #1, #9 and #12). Nothing here
//! puts H5P.MathDisplay anywhere except where the app ships it.

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use h5p_core::package::copy_dir_recursive;
use h5p_core::{
    CoreAssetManifest, H5pAssetPaths, InstallOutcome, LibrarySet, SavePayload, WorkspaceManager,
};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;

const SECRET: &str = "freshsecret0123456789abcdef01234";
const HOST: &str = "127.0.0.1:43214";
const MATH: &str = "H5P.MathDisplay-1.0";
const MATH_SCRIPT: &str = "H5P.MathDisplay-1.0/dist/h5p-math-display.js";

/// The app's folder with the bundled library, and a user library folder that doesn't exist yet.
fn fresh_installation(tmp: &Path) -> Arc<WorkspaceManager> {
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let assets = tmp.join("assets");
    for part in ["core", "editor"] {
        copy_dir_recursive(&data.join(part), &assets.join(part)).unwrap();
    }
    copy_dir_recursive(
        &data.join("mathjax-libs/dist-addon").join(MATH),
        &assets.join("bundled-libraries").join(MATH),
    )
    .unwrap();
    // `discover` prefers this variable to the folder it is given.
    std::env::remove_var("H5P_STUDIO_ASSETS_DIR");
    let paths = H5pAssetPaths::discover(&[assets], Some(tmp.join("user"))).unwrap();
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    let ws = WorkspaceManager::new(paths, manifest).unwrap();
    ws.set_install_approver(Arc::new(|_| Box::pin(async { true })));
    Arc::new(ws)
}

/// A package with one content type and no H5P.MathDisplay, as the Hub delivers it.
fn content_type(tmp: &Path, name: &str) -> PathBuf {
    let path = tmp.join(format!("{name}.h5p"));
    let version = json!({ "machineName": name, "majorVersion": 1, "minorVersion": 0 });
    let mut library = version.clone();
    for (key, value) in [
        ("title", json!(name)),
        ("patchVersion", json!(0)),
        ("runnable", json!(1)),
        ("preloadedJs", json!([{ "path": "main.js" }])),
    ] {
        library[key] = value;
    }
    let h5p = json!({
        "title": name, "language": "en", "mainLibrary": name, "embedTypes": ["iframe"],
        "preloadedDependencies": [version]
    });
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for (file, text) in [
        ("h5p.json".to_string(), h5p.to_string()),
        ("content/content.json".to_string(), "{}".to_string()),
        (format!("{name}-1.0/library.json"), library.to_string()),
        (format!("{name}-1.0/semantics.json"), "[]".to_string()),
        (format!("{name}-1.0/main.js"), "/* main */".to_string()),
    ] {
        zip.start_file(file, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

async fn get(ws: &Arc<WorkspaceManager>, uri: &str) -> String {
    let app = h5p_core::server::build_router(ws.clone(), SECRET, HOST);
    let req = Request::builder()
        .uri(format!("/{SECRET}{uri}"))
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK, "{uri}");
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    String::from_utf8_lossy(&body).into_owned()
}

/// New document first, then its content type: the order in the app.
async fn new_document_with(ws: &Arc<WorkspaceManager>, tmp: &Path, name: &str) -> String {
    let id = ws.create_new(LibrarySet::V128).unwrap().session_id;
    let outcome = ws
        .install_libraries_from_file(Some(&id), &content_type(tmp, name))
        .await
        .unwrap();
    assert!(matches!(outcome, InstallOutcome::Installed(_)), "{name}");
    id
}

fn payload(name: &str, text: &str) -> SavePayload {
    SavePayload {
        main_library: format!("{name} 1.0"),
        params: json!({ "text": text }),
        metadata: json!({ "title": "New" }),
    }
}

#[tokio::test]
async fn formulas_in_new_content_are_typeset_in_preview_and_saved_file() {
    for formula in [r"<p>\(\pi\)</p>", r"<p>\[x^2\]</p>", "<p>$$x^2$$</p>"] {
        let tmp = tempfile::tempdir().unwrap();
        let ws = fresh_installation(tmp.path());
        assert!(!tmp.path().join("user").join(MATH).exists());
        let id = new_document_with(&ws, tmp.path(), "Test.Text").await;
        ws.apply_editor_state(&id, payload("Test.Text", formula))
            .unwrap();
        let player = get(&ws, &format!("/view/player/{id}")).await;
        assert!(player.contains(MATH_SCRIPT), "{formula}");

        let file = tmp.path().join("saved.h5p");
        ws.save_session(&id, payload("Test.Text", formula), Some(file.clone()))
            .await
            .unwrap();
        let mut zip = zip::ZipArchive::new(fs::File::open(&file).unwrap()).unwrap();
        let names: Vec<String> = zip.file_names().map(str::to_string).collect();
        assert!(names.iter().any(|n| n == MATH_SCRIPT), "{names:?}");
        assert!(!names.iter().any(|n| n.ends_with('/')), "{names:?}");
        let mut h5p = String::new();
        zip.by_name("h5p.json")
            .unwrap()
            .read_to_string(&mut h5p)
            .unwrap();
        let h5p: Value = serde_json::from_str(&h5p).unwrap();
        let listed = h5p["preloadedDependencies"].as_array().unwrap();
        assert!(
            listed.iter().any(|d| d["machineName"] == "H5P.MathDisplay"),
            "{h5p:#}"
        );
    }
}

#[tokio::test]
async fn new_content_without_a_formula_does_not_carry_the_library() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = fresh_installation(tmp.path());
    let id = new_document_with(&ws, tmp.path(), "Test.Text").await;
    ws.apply_editor_state(&id, payload("Test.Text", "<p>5 $</p>"))
        .unwrap();
    let player = get(&ws, &format!("/view/player/{id}")).await;
    assert!(!player.contains(MATH_SCRIPT));
}

#[tokio::test]
async fn the_visual_editors_typeset_formulas_right_after_installing_them() {
    for name in [
        "H5P.DragQuestion",
        "H5P.CoursePresentation",
        "H5P.InteractiveVideo",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let ws = fresh_installation(tmp.path());
        let id = new_document_with(&ws, tmp.path(), name).await;
        let editor = get(
            &ws,
            &format!(
                "/h5p/ajax/{id}?action=libraries&machineName={name}&majorVersion=1&minorVersion=0"
            ),
        )
        .await;
        let editor: Value = serde_json::from_str(&editor).unwrap();
        let scripts = editor["javascript"].as_array().unwrap();
        let position = |file: &str| {
            scripts
                .iter()
                .position(|s| s.as_str().unwrap().contains(file))
        };
        let own = position("/main.js").expect("the editor's own script");
        let math = position(MATH_SCRIPT).unwrap_or_else(|| panic!("{name}: {scripts:?}"));
        assert!(own < math, "{name}");
    }
}
