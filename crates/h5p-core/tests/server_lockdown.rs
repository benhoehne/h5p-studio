use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const TEST_SECRET: &str = "0123456789abcdef0123456789abcdef";
const TEST_HOST: &str = "127.0.0.1:45678";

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

fn extract_attr_urls(html: &str, needle: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let mut rest = html;
    while let Some(idx) = rest.find(needle) {
        let after = &rest[idx + needle.len()..];
        if let Some(end) = after.find('"') {
            let url = &after[..end];
            if url.starts_with('/') {
                urls.push(url.to_string());
            }
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    urls
}

fn extract_h5p_integration(html: &str) -> Value {
    let marker = "window.H5PIntegration=";
    let start = html.find(marker).expect("H5PIntegration missing") + marker.len();
    let rest = &html[start..];
    let end = rest
        .find(";window.__H5P_STUDIO_INIT__=")
        .or_else(|| rest.find(";</script>"))
        .expect("end of H5PIntegration JSON missing");
    let unescaped = rest[..end].replace("<\\/", "</");
    serde_json::from_str(&unescaped).expect("valid H5PIntegration JSON")
}

fn collect_relative_urls_from_json(val: &Value, out: &mut BTreeSet<String>) {
    match val {
        Value::String(s) => {
            if s.starts_with('/') {
                out.insert(s.clone());
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_relative_urls_from_json(v, out);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                collect_relative_urls_from_json(v, out);
            }
        }
        _ => {}
    }
}

#[tokio::test]
async fn prefix_and_host_enforcement_and_no_cors_headers() {
    let ws = synthetic_workspace();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    // 1. Without prefix -> 404
    let no_prefix = Request::builder()
        .method(Method::GET)
        .uri("/health")
        .header(header::HOST, TEST_HOST)
        .header(header::ORIGIN, "https://evil.example")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(no_prefix).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    assert!(res
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .is_none());

    // 2. Wrong prefix -> 404
    let wrong_prefix = Request::builder()
        .method(Method::GET)
        .uri("/ffffffffffffffffffffffffffffffff/health")
        .header(header::HOST, TEST_HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(wrong_prefix).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    assert!(res
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .is_none());

    // 3. Right prefix + wrong Host -> 404
    let wrong_host = Request::builder()
        .method(Method::GET)
        .uri(format!("/{TEST_SECRET}/health"))
        .header(header::HOST, "evil.example")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(wrong_host).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 4. Right prefix + missing Host -> 404
    let missing_host = Request::builder()
        .method(Method::GET)
        .uri(format!("/{TEST_SECRET}/health"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(missing_host).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 5. Right prefix + right Host -> 200 and no Access-Control-Allow-Origin header
    let ok_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/{TEST_SECRET}/health"))
        .header(header::HOST, TEST_HOST)
        .header(header::ORIGIN, "https://evil.example")
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(ok_req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .is_none());
}

#[tokio::test]
async fn every_url_in_player_and_editor_pages_starts_with_secret_prefix() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    ws.apply_editor_state(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({ "text": "Hello" }),
            metadata: json!({ "title": "Prefix Check" }),
        },
    )
    .unwrap();

    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);
    let expected_prefix = format!("/{TEST_SECRET}/");

    for page in ["player", "editor"] {
        let req = Request::builder()
            .method(Method::GET)
            .uri(format!("/{TEST_SECRET}/view/{page}/{}", doc.session_id))
            .header(header::HOST, TEST_HOST)
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert!(res
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());

        let html = String::from_utf8(
            to_bytes(res.into_body(), 4 * 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();

        let mut urls = BTreeSet::new();
        for u in extract_attr_urls(&html, "href=\"") {
            urls.insert(u);
        }
        for u in extract_attr_urls(&html, "src=\"") {
            urls.insert(u);
        }
        let integration = extract_h5p_integration(&html);
        collect_relative_urls_from_json(&integration, &mut urls);

        assert!(!urls.is_empty(), "{page} page should contain URLs");
        for u in &urls {
            assert!(
                u.starts_with(&expected_prefix),
                "{page} page emitted unprefixed URL: `{u}` (expected prefix `{expected_prefix}`)"
            );
        }
    }
}

#[tokio::test]
async fn start_server_generates_secret_and_enforces_host() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let ws = synthetic_workspace();
    let server = h5p_core::start_server(ws).await.expect("start server");
    assert_eq!(server.secret.len(), 32);
    assert_eq!(
        server.base_url,
        format!("http://127.0.0.1:{}/{}", server.port(), server.secret)
    );

    async fn raw_get(addr: std::net::SocketAddr, path: &str, host: &str) -> String {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut buf = String::new();
        stream.read_to_string(&mut buf).await.unwrap();
        buf
    }

    let valid_host = format!("127.0.0.1:{}", server.port());
    let ok = raw_get(
        server.addr,
        &format!("/{}/health", server.secret),
        &valid_host,
    )
    .await;
    assert!(ok.starts_with("HTTP/1.1 200 OK"));
    assert!(!ok
        .to_ascii_lowercase()
        .contains("access-control-allow-origin"));

    let no_prefix = raw_get(server.addr, "/health", &valid_host).await;
    assert!(no_prefix.starts_with("HTTP/1.1 404 Not Found"));

    let bad_host = raw_get(
        server.addr,
        &format!("/{}/health", server.secret),
        "evil.example",
    )
    .await;
    assert!(bad_host.starts_with("HTTP/1.1 404 Not Found"));
}
