//! Editor add-ons (issue #9): the editors of Drag & Drop, Course Presentation and Interactive Video
//! show rendered content, so H5P.MathDisplay is loaded with them and formulas are typeset as in the
//! player (as Lumi does with h5p-nodejs-library's `editorAddons`). Libraries can also ask for it
//! themselves with `addTo.editor.machineNames`.

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;

const SECRET: &str = "editoraddonsecret0123456789abcdef";
const HOST: &str = "127.0.0.1:43212";

fn data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

/// Fixture set with H5P.DragQuestion, Test.Main and an add-on declaring `addTo.editor`, but no
/// H5P.MathDisplay. MathDisplay is installed into the user library folder by the tests.
fn workspace(user_libs: &Path, with_mathjax: bool) -> Arc<WorkspaceManager> {
    let root = data();
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("mathjax-libs/editor-addon")),
        user_libraries_dir: Some(user_libs.to_path_buf()),
        mathjax_dir: with_mathjax.then(|| root.join("mathjax")),
    };
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    Arc::new(WorkspaceManager::new(paths, manifest).unwrap())
}

/// Copies a MathDisplay fixture (`legacy-addon` or `dist-addon`) into the user library folder.
fn install_math_display(user_libs: &Path, variant: &str) {
    let src = data()
        .join("mathjax-libs")
        .join(variant)
        .join("H5P.MathDisplay-1.0");
    h5p_core::package::copy_dir_recursive(&src, &user_libs.join("H5P.MathDisplay-1.0")).unwrap();
}

async fn get(app: &axum::Router, uri: String) -> (StatusCode, String) {
    let req = Request::builder()
        .uri(uri)
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

/// The library data the editor loads for `machine major.minor`: (status, javascript, css).
async fn library_assets(
    app: &axum::Router,
    sid: &str,
    machine: &str,
    major: u32,
    minor: u32,
) -> (StatusCode, Vec<String>, Vec<String>) {
    let (status, body) = get(
        app,
        format!(
            "/{SECRET}/h5p/ajax/{sid}?action=libraries&machineName={machine}&majorVersion={major}&minorVersion={minor}"
        ),
    )
    .await;
    if status != StatusCode::OK {
        return (status, Vec::new(), Vec::new());
    }
    let json: Value = serde_json::from_str(&body).unwrap();
    let list = |key: &str| -> Vec<String> {
        json[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    };
    (status, list("javascript"), list("css"))
}

fn position(list: &[String], needle: &str) -> Option<usize> {
    list.iter().position(|u| u.contains(needle))
}

fn editor_integration(html: &str) -> Value {
    let marker = "window.H5PIntegration=";
    let start = html.find(marker).unwrap() + marker.len();
    let end = start + html[start..].find(";window.__H5P_STUDIO_INIT__").unwrap();
    serde_json::from_str(&html[start..end]).unwrap()
}

#[tokio::test]
async fn drag_question_editor_loads_math_display_after_its_own_scripts() {
    let user = tempfile::tempdir().unwrap();
    install_math_display(user.path(), "legacy-addon");
    let ws = workspace(user.path(), true);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, SECRET, HOST);

    let (status, js, _) = library_assets(&app, &doc.session_id, "H5P.DragQuestion", 1, 15).await;
    assert_eq!(status, StatusCode::OK);
    let own = position(&js, "H5P.DragQuestion-1.15/dq.js").expect("own script");
    let math = position(&js, "H5P.MathDisplay-1.0/scripts/mathdisplay.js")
        .unwrap_or_else(|| panic!("MathDisplay missing from the editor's library data: {js:?}"));
    assert!(
        own < math,
        "MathDisplay must come after the library's own scripts: {js:?}"
    );
    assert_eq!(
        js.iter().filter(|u| u.contains("mathdisplay.js")).count(),
        1
    );
}

#[tokio::test]
async fn other_editors_get_no_math_display_but_declared_editor_addons() {
    let user = tempfile::tempdir().unwrap();
    install_math_display(user.path(), "legacy-addon");
    let ws = workspace(user.path(), true);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, SECRET, HOST);

    let (status, js, css) = library_assets(&app, &doc.session_id, "Test.Main", 1, 0).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        position(&js, "mathdisplay.js").is_none(),
        "Test.Main is not a MathDisplay editor target: {js:?}"
    );
    // Test.EditorAddon declares addTo.editor.machineNames = ["Test.Main"]; its dependency first.
    let dep = position(&js, "Test.AddonDep-1.0/dep.js").expect("add-on dependency script");
    let addon = position(&js, "Test.EditorAddon-1.0/addon.js").expect("declared editor add-on");
    let own = position(&js, "Test.Main-1.0/main.js").expect("own script");
    assert!(
        own < dep && dep < addon,
        "order: own, add-on dependency, add-on: {js:?}"
    );
    assert!(
        position(&css, "Test.AddonDep-1.0/dep.css").is_some(),
        "{css:?}"
    );
}

#[tokio::test]
async fn math_display_installed_later_reaches_the_editor_without_stale_cache() {
    let user = tempfile::tempdir().unwrap();
    let ws = workspace(user.path(), true);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws.clone(), SECRET, HOST);

    let (_, js, _) = library_assets(&app, &doc.session_id, "H5P.DragQuestion", 1, 15).await;
    assert!(
        position(&js, "mathdisplay.js").is_none(),
        "nothing to add without MathDisplay installed: {js:?}"
    );

    install_math_display(user.path(), "legacy-addon");
    ws.rescan_libraries().unwrap();
    let (_, js, _) = library_assets(&app, &doc.session_id, "H5P.DragQuestion", 1, 15).await;
    assert!(
        position(&js, "H5P.MathDisplay-1.0/scripts/mathdisplay.js").is_some(),
        "MathDisplay installed during the session must reach the editor: {js:?}"
    );
}

#[tokio::test]
async fn switching_the_library_set_does_not_serve_cached_library_data() {
    let user = tempfile::tempdir().unwrap();
    let ws = workspace(user.path(), true);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws.clone(), SECRET, HOST);

    let (status, _, _) = library_assets(&app, &doc.session_id, "H5P.DragQuestion", 1, 15).await;
    assert_eq!(status, StatusCode::OK);

    // The classic fixture set has no H5P.DragQuestion.
    ws.set_library_set(&doc.session_id, LibrarySet::Classic)
        .unwrap();
    let (status, _, _) = library_assets(&app, &doc.session_id, "H5P.DragQuestion", 1, 15).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "library data cached for the old library set must not be served"
    );
}

#[tokio::test]
async fn editor_page_points_legacy_math_display_at_local_mathjax() {
    let user = tempfile::tempdir().unwrap();
    install_math_display(user.path(), "legacy-addon");
    let ws = workspace(user.path(), true);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, SECRET, HOST);

    let (status, html) = get(&app, format!("/{SECRET}/view/editor/{}", doc.session_id)).await;
    assert_eq!(status, StatusCode::OK);
    let integration = editor_integration(&html);
    let mathjax = &integration["libraryConfig"]["H5P.MathDisplay"]["renderer"]["mathjax"];
    assert_eq!(mathjax["src"], format!("/{SECRET}/h5p/mathjax/MathJax.js"));
    // Text fields being edited (CKEditor 5) must never be typeset.
    let ignore = mathjax["config"]["tex2jax"]["ignoreClass"]
        .as_str()
        .unwrap();
    for class in ["ckeditor", "ck-editor__editable"] {
        assert!(
            ignore.contains(class),
            "ignoreClass {ignore:?} must cover {class}"
        );
    }
}

#[tokio::test]
async fn editor_page_leaves_modern_math_display_alone() {
    let user = tempfile::tempdir().unwrap();
    install_math_display(user.path(), "dist-addon");
    let ws = workspace(user.path(), true);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, SECRET, HOST);

    let (_, html) = get(&app, format!("/{SECRET}/view/editor/{}", doc.session_id)).await;
    let integration = editor_integration(&html);
    assert!(
        integration.get("libraryConfig").is_none(),
        "MathDisplay with bundled MathJax 3 needs no config: {:?}",
        integration.get("libraryConfig")
    );
}
