use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const TEST_SECRET: &str = "wp14secret0123456789abcdef012345";
const TEST_HOST: &str = "127.0.0.1:47890";

fn synthetic_workspace() -> Arc<WorkspaceManager> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: None,
        mathjax_dir: None,
    };
    let manifest = CoreAssetManifest::embedded_v128().expect("manifest should parse");
    Arc::new(WorkspaceManager::new(paths, manifest).expect("synthetic workspace init"))
}

fn extract_integration(html: &str) -> Value {
    let marker = "window.H5PIntegration=";
    let start = html.find(marker).expect("H5PIntegration missing") + marker.len();
    let rest = &html[start..];
    let end = rest.find(";</script>").expect("end of H5PIntegration");
    let unescaped = rest[..end].replace("<\\/", "</");
    serde_json::from_str(&unescaped).expect("valid H5PIntegration JSON")
}

async fn get_player_integration(app: &Router, sid: &str) -> Value {
    let req = Request::builder()
        .method(Method::GET)
        .uri(format!("/{TEST_SECRET}/view/player/{sid}"))
        .header(header::HOST, TEST_HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let html = String::from_utf8(
        to_bytes(res.into_body(), 4 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    extract_integration(&html)
}

async fn post_user_data(app: &Router, sid: &str, form_body: &str) -> StatusCode {
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!(
            "/{TEST_SECRET}/h5p/content-user-data/{sid}/{sid}/state/0"
        ))
        .header(header::HOST, TEST_HOST)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form_body.to_string()))
        .unwrap();
    app.clone().oneshot(req).await.unwrap().status()
}

#[tokio::test]
async fn learner_state_stores_preloads_deletes_and_resets_on_param_change() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let sid = doc.session_id.clone();
    ws.apply_editor_state(
        &sid,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({ "text": "Question 1" }),
            metadata: json!({ "title": "State Test" }),
        },
    )
    .unwrap();
    let app = h5p_core::server::build_router(ws.clone(), TEST_SECRET, TEST_HOST);
    let cid_key = format!("cid-{sid}");

    // 1. Reading with nothing stored returns boolean false
    let get_empty = Request::builder()
        .method(Method::GET)
        .uri(format!(
            "/{TEST_SECRET}/h5p/content-user-data/{sid}/{sid}/state/0"
        ))
        .header(header::HOST, TEST_HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(get_empty).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 64 * 1024).await.unwrap()).unwrap();
    assert_eq!(body, json!({ "success": true, "data": false }));

    // Player page includes H5PIntegration.user and default empty state
    let init_integration = get_player_integration(&app, &sid).await;
    assert_eq!(
        init_integration.get("user"),
        Some(&json!({ "name": "H5P Studio", "mail": "studio@localhost" }))
    );
    assert_eq!(
        init_integration["contents"][&cid_key]["contentUserData"],
        json!([{ "state": "{}" }])
    );

    // 2. Post state -> next player page contains the stored state
    let stored_state = r#"{"answers":[1,2]}"#;
    assert_eq!(
        post_user_data(
            &app,
            &sid,
            "data=%7B%22answers%22%3A%5B1%2C2%5D%7D&preload=1&invalidate=1"
        )
        .await,
        StatusCode::OK
    );
    let after_post = get_player_integration(&app, &sid).await;
    assert_eq!(
        after_post["contents"][&cid_key]["contentUserData"],
        json!([{ "state": stored_state }])
    );

    // Identical params preserve state
    ws.apply_editor_state(
        &sid,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({ "text": "Question 1" }),
            metadata: json!({ "title": "State Test" }),
        },
    )
    .unwrap();
    assert_eq!(
        get_player_integration(&app, &sid).await["contents"][&cid_key]["contentUserData"],
        json!([{ "state": stored_state }])
    );

    // 3. Changing params clears stored state
    ws.apply_editor_state(
        &sid,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({ "text": "Question 1 edited" }),
            metadata: json!({ "title": "State Test" }),
        },
    )
    .unwrap();
    assert_eq!(
        get_player_integration(&app, &sid).await["contents"][&cid_key]["contentUserData"],
        json!([{ "state": "{}" }])
    );

    // 4. Post state again, then post data=0 -> removed and player page has empty state again
    assert_eq!(
        post_user_data(
            &app,
            &sid,
            "data=%7B%22score%22%3A5%7D&preload=1&invalidate=1"
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        get_player_integration(&app, &sid).await["contents"][&cid_key]["contentUserData"],
        json!([{ "state": r#"{"score":5}"# }])
    );

    assert_eq!(
        post_user_data(&app, &sid, "data=0&preload=1&invalidate=1").await,
        StatusCode::OK
    );
    assert_eq!(
        get_player_integration(&app, &sid).await["contents"][&cid_key]["contentUserData"],
        json!([{ "state": "{}" }])
    );
}
