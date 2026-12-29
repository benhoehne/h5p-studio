//! Serve-time hotfixes for bugs in third-party H5P code (see `h5p_core::compat`).

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::json;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;

const TEST_SECRET: &str = "hotfix0secret0123456789abcdef012";
const TEST_HOST: &str = "127.0.0.1:46790";

const UNGUARDED: &str =
    "H5PEditor.findField('behaviour/dragHandleVisibility', parent.parent).$item.find('input');";
const GUARDED: &str = "(H5PEditor.findField('behaviour/dragHandleVisibility', parent.parent) || { $item: H5P.jQuery('<div><input type=\"checkbox\"></div>') }).$item.find('input');";

/// The affected part of H5PEditor.DragQuestion 1.10.27.
fn drag_question_editor_js() -> String {
    format!(
        "H5PEditor.widgets.dragQuestion = H5PEditor.DragQuestion = (function ($, DragNBar) {{\n\
         \x20 parent.ready(() => {{\n\
         \x20   const dragHandleCheckbox = {UNGUARDED}\n\
         \x20   this.setDragHandleVisibility(dragHandleCheckbox.get(0).checked);\n\
         \x20 }});\n\
         }})(H5P.jQuery, H5P.DragNBar);\n"
    )
}

fn write_library(
    user_dir: &Path,
    folder: &str,
    library_json: serde_json::Value,
    files: &[(&str, &str)],
) {
    let dir = user_dir.join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("library.json"),
        serde_json::to_vec(&library_json).unwrap(),
    )
    .unwrap();
    for (name, body) in files {
        std::fs::write(dir.join(name), body).unwrap();
    }
}

fn workspace_with_drag_question_editor(user_dir: &Path) -> Arc<WorkspaceManager> {
    let core_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/core");
    workspace(user_dir, core_dir)
}

fn workspace(user_dir: &Path, core_dir: PathBuf) -> Arc<WorkspaceManager> {
    write_library(
        user_dir,
        "H5PEditor.DragQuestion-1.10",
        json!({
            "title": "Drag Question Editor", "machineName": "H5PEditor.DragQuestion",
            "majorVersion": 1, "minorVersion": 10, "patchVersion": 27, "runnable": 0,
            "preloadedJs": [{ "path": "H5PEditor.DragQuestion.js" }, { "path": "other.js" }]
        }),
        &[
            ("H5PEditor.DragQuestion.js", &drag_question_editor_js()),
            ("other.js", &format!("// {UNGUARDED}\n")),
        ],
    );
    // Another library whose file happens to contain the same text must not be touched.
    write_library(
        user_dir,
        "H5P.Unrelated-1.0",
        json!({
            "title": "Unrelated", "machineName": "H5P.Unrelated",
            "majorVersion": 1, "minorVersion": 0, "patchVersion": 0, "runnable": 0,
            "preloadedJs": [{ "path": "H5PEditor.DragQuestion.js" }]
        }),
        &[("H5PEditor.DragQuestion.js", &drag_question_editor_js())],
    );

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir,
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: Some(user_dir.to_path_buf()),
        mathjax_dir: None,
    };
    Arc::new(WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap())
}

async fn get(app: &axum::Router, uri: &str) -> (StatusCode, axum::http::HeaderMap, String) {
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::HOST, TEST_HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn drag_question_editor_is_served_with_guarded_drag_handle_lookup() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace_with_drag_question_editor(tmp.path());
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    let session_uri = format!(
        "/{TEST_SECRET}/h5p/libraries/{}/H5PEditor.DragQuestion-1.10/H5PEditor.DragQuestion.js?version=1.10.27",
        doc.session_id
    );
    let global_uri = format!(
        "/{TEST_SECRET}/h5p/libraries/H5PEditor.DragQuestion-1.10/H5PEditor.DragQuestion.js"
    );
    for uri in [session_uri, global_uri] {
        let (status, headers, body) = get(&app, &uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert!(body.contains(GUARDED), "{uri}: guard missing in\n{body}");
        assert!(
            !body.contains(UNGUARDED),
            "{uri}: unguarded lookup still served"
        );
        assert!(
            body.ends_with("})(H5P.jQuery, H5P.DragNBar);\n"),
            "{uri}: rest of file kept"
        );
        let content_type = headers[header::CONTENT_TYPE].to_str().unwrap();
        assert!(content_type.contains("javascript"), "{uri}: {content_type}");
        assert_eq!(
            headers[header::CACHE_CONTROL],
            "public, max-age=86400, immutable",
            "{uri}"
        );
    }

    // The file on disk is not modified.
    let on_disk = std::fs::read_to_string(
        tmp.path()
            .join("H5PEditor.DragQuestion-1.10/H5PEditor.DragQuestion.js"),
    )
    .unwrap();
    assert!(on_disk.contains(UNGUARDED));
}

#[tokio::test]
async fn other_files_and_libraries_are_served_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace_with_drag_question_editor(tmp.path());
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);
    let sid = &doc.session_id;

    let (status, _, body) = get(
        &app,
        &format!("/{TEST_SECRET}/h5p/libraries/{sid}/H5PEditor.DragQuestion-1.10/other.js"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, format!("// {UNGUARDED}\n"));

    let (status, _, body) = get(
        &app,
        &format!("/{TEST_SECRET}/h5p/libraries/{sid}/H5P.Unrelated-1.0/H5PEditor.DragQuestion.js"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, drag_question_editor_js());

    let (status, _, _) = get(
        &app,
        &format!("/{TEST_SECRET}/h5p/libraries/{sid}/H5PEditor.DragQuestion-1.10/missing.js"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// `asyncSerial` from js/h5p-content-upgrade-process.js of H5P core 1.28.
const UPGRADE_PROCESS_JS: &str = "  var asyncSerial = function (obj, process, finished) {
    var check = function (err) {
      // We need to use a real async function in order for the stack to clear.
      setTimeout(function () {
        i++;
        next();
      }, 0);
    };
    check(); // Start
  };
";

#[tokio::test]
async fn content_upgrade_process_is_served_without_clamped_timers() {
    let tmp = tempfile::tempdir().unwrap();
    let core_dir = tmp.path().join("core");
    std::fs::create_dir_all(core_dir.join("js")).unwrap();
    let synthetic_core = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/core");
    std::fs::copy(synthetic_core.join("js/h5p.js"), core_dir.join("js/h5p.js")).unwrap();
    std::fs::write(
        core_dir.join("js/h5p-content-upgrade-process.js"),
        UPGRADE_PROCESS_JS,
    )
    .unwrap();
    let user_dir = tmp.path().join("user");
    std::fs::create_dir_all(&user_dir).unwrap();
    let app = h5p_core::server::build_router(
        workspace(&user_dir, core_dir.clone()),
        TEST_SECRET,
        TEST_HOST,
    );

    let (status, headers, body) = get(
        &app,
        &format!("/{TEST_SECRET}/h5p/core/js/h5p-content-upgrade-process.js?version=1.28"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !body.contains("      setTimeout(function () {\n        i++;"),
        "{body}"
    );
    assert!(body.contains("new MessageChannel()"), "{body}");
    assert!(body.contains("})())(function () {\n        i++;"), "{body}");
    assert!(body.starts_with("  var asyncSerial = function (obj, process, finished) {\n"));
    assert!(headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("javascript"));
    assert_eq!(
        headers[header::CACHE_CONTROL],
        "public, max-age=86400, immutable"
    );

    // Other core files still come from the plain file service, unchanged.
    let (status, _, body) = get(&app, &format!("/{TEST_SECRET}/h5p/core/js/h5p.js")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        std::fs::read_to_string(core_dir.join("js/h5p.js")).unwrap()
    );

    // A core release without the snippet is served as is; a missing file is a 404.
    std::fs::write(
        core_dir.join("js/h5p-content-upgrade-process.js"),
        "// fixed upstream\n",
    )
    .unwrap();
    let (status, _, body) = get(
        &app,
        &format!("/{TEST_SECRET}/h5p/core/js/h5p-content-upgrade-process.js"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "// fixed upstream\n");
    std::fs::remove_file(core_dir.join("js/h5p-content-upgrade-process.js")).unwrap();
    let (status, _, _) = get(
        &app,
        &format!("/{TEST_SECRET}/h5p/core/js/h5p-content-upgrade-process.js"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn drag_and_drop_stylesheets_are_served_without_mathjax_span_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace_with_drag_question_editor(tmp.path());
    let rule = ".h5p-theme .h5p-draggable span:not(.h5p-hidden-read){display:block;line-height:1}";
    write_library(
        tmp.path(),
        "H5P.Components-1.0",
        json!({
            "title": "Components", "machineName": "H5P.Components",
            "majorVersion": 1, "minorVersion": 0, "patchVersion": 97, "runnable": 0,
            "preloadedCss": [{ "path": "dist/h5p-components.css" }]
        }),
        &[],
    );
    std::fs::create_dir_all(tmp.path().join("H5P.Components-1.0/dist")).unwrap();
    std::fs::write(
        tmp.path()
            .join("H5P.Components-1.0/dist/h5p-components.css"),
        rule,
    )
    .unwrap();
    ws.rescan_libraries().unwrap();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    let (status, headers, body) = get(
        &app,
        &format!(
            "/{TEST_SECRET}/h5p/libraries/{}/H5P.Components-1.0/dist/h5p-components.css?version=1.0.97",
            doc.session_id
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.starts_with(
            ".h5p-theme .h5p-draggable span:not(.h5p-hidden-read):not(:where(.MathJax_Preview,"
        ),
        "{body}"
    );
    assert!(body.ends_with("{display:block;line-height:1}"), "{body}");
    let content_type = headers[header::CONTENT_TYPE].to_str().unwrap();
    assert!(content_type.starts_with("text/css"), "{content_type}");
    assert_eq!(
        std::fs::read_to_string(
            tmp.path()
                .join("H5P.Components-1.0/dist/h5p-components.css")
        )
        .unwrap(),
        rule,
        "the file on disk is not modified"
    );
}

/// The end of `create` in scripts/youtube.js of H5P.Video, up to 1.6.76 and from 1.6.79 on.
const YOUTUBE_JS_BROKEN: &str = "      player = new YT.Player(id, {});\n      player.g.style = \"position:absolute;top:0;left:0;width:100%;height:100%;\";\n    };\n";
const YOUTUBE_JS_FIXED: &str = "      player = new YT.Player(id, {});\n      player.getIframe().style = \"position:absolute;top:0;left:0;width:100%;height:100%;\";\n    };\n";

fn workspace_with_video(user_dir: &Path, patch: u32, youtube_js: &str) -> Arc<WorkspaceManager> {
    std::fs::create_dir_all(user_dir.join("H5P.Video-1.6/scripts")).unwrap();
    write_library(
        user_dir,
        "H5P.Video-1.6",
        json!({
            "title": "Video", "machineName": "H5P.Video",
            "majorVersion": 1, "minorVersion": 6, "patchVersion": patch, "runnable": 1,
            "embedTypes": ["iframe"],
            "preloadedJs": [{ "path": "scripts/youtube.js" }]
        }),
        &[("scripts/youtube.js", youtube_js), ("semantics.json", "[]")],
    );
    let core_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/core");
    workspace(user_dir, core_dir)
}

async fn served_youtube_js(patch: u32, youtube_js: &str) -> [String; 2] {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace_with_video(tmp.path(), patch, youtube_js);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);
    let file = "H5P.Video-1.6/scripts/youtube.js";
    let session_uri = format!(
        "/{TEST_SECRET}/h5p/libraries/{}/{file}?version=1.6.{patch}",
        doc.session_id
    );
    let global_uri = format!("/{TEST_SECRET}/h5p/libraries/{file}");
    let (status, _, session_body) = get(&app, &session_uri).await;
    assert_eq!(status, StatusCode::OK, "{session_uri}");
    let (status, _, global_body) = get(&app, &global_uri).await;
    assert_eq!(status, StatusCode::OK, "{global_uri}");
    [session_body, global_body]
}

#[tokio::test]
async fn youtube_player_is_served_with_the_public_iframe_getter() {
    assert_eq!(
        served_youtube_js(66, YOUTUBE_JS_BROKEN).await,
        [YOUTUBE_JS_FIXED, YOUTUBE_JS_FIXED]
    );
}

#[tokio::test]
async fn fixed_youtube_player_is_served_unchanged() {
    assert_eq!(
        served_youtube_js(79, YOUTUBE_JS_FIXED).await,
        [YOUTUBE_JS_FIXED, YOUTUBE_JS_FIXED]
    );
}

#[tokio::test]
async fn saved_package_keeps_the_original_youtube_player() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace_with_video(tmp.path(), 66, YOUTUBE_JS_BROKEN);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let out = tempfile::tempdir().unwrap();
    let dst = out.path().join("video.h5p");
    ws.save_session(
        &doc.session_id,
        SavePayload {
            main_library: "H5P.Video 1.6".into(),
            params: json!({}),
            metadata: json!({ "title": "Video" }),
        },
        Some(dst.clone()),
    )
    .await
    .unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&dst).unwrap()).unwrap();
    let mut saved = String::new();
    zip.by_name("H5P.Video-1.6/scripts/youtube.js")
        .unwrap()
        .read_to_string(&mut saved)
        .unwrap();
    assert_eq!(saved, YOUTUBE_JS_BROKEN);
}
