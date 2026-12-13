use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use h5p_core::defaults::{
    default_client_l10n, default_copyright_semantics, default_metadata_semantics,
};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const TEST_SECRET: &str = "wp15secret0123456789abcdef012345";
const TEST_HOST: &str = "127.0.0.1:48901";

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

fn extract_editor_integration(html: &str) -> Value {
    let marker = "window.H5PIntegration=";
    let start = html.find(marker).expect("H5PIntegration missing") + marker.len();
    let rest = &html[start..];
    let end = rest
        .find(";window.__H5P_STUDIO_INIT__=")
        .expect("end of H5PIntegration");
    let unescaped = rest[..end].replace("<\\/", "</");
    serde_json::from_str(&unescaped).expect("valid H5PIntegration JSON")
}

#[tokio::test]
async fn editor_resolves_de_fr_es_pt_br_and_falls_back_to_en() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let app = h5p_core::server::build_router(ws, TEST_SECRET, TEST_HOST);

    let cases = [
        ("de", "de", "language/de.js", "Vollbild"),
        ("de-AT", "de", "language/de.js", "Vollbild"),
        ("fr", "fr", "language/fr.js", "Plein écran"),
        ("es-MX", "es", "language/es.js", "Pantalla completa"),
        ("pt-BR", "pt-br", "language/pt-br.js", "Fullscreen"),
        ("xx", "en", "language/en.js", "Fullscreen"),
    ];

    for (query_lang, expected_lang, expected_file, expected_fullscreen) in cases {
        let req = Request::builder()
            .method(Method::GET)
            .uri(format!(
                "/{TEST_SECRET}/view/editor/{}?lang={query_lang}",
                doc.session_id
            ))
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

        assert!(
            html.contains(&format!("/h5p/editor/{expected_file}?version=")),
            "lang={query_lang}: host page missing {expected_file}"
        );
        let integration = extract_editor_integration(&html);
        assert_eq!(
            integration["editor"]["language"].as_str(),
            Some(expected_lang),
            "lang={query_lang}: unexpected editor.language"
        );
        assert_eq!(
            integration["l10n"]["H5P"]["fullscreen"].as_str(),
            Some(expected_fullscreen),
            "lang={query_lang}: unexpected l10n.H5P.fullscreen"
        );

        let js_assets = integration["editor"]["assets"]["js"]
            .as_array()
            .expect("editor.assets.js array");
        let h5peditor_pos = js_assets
            .iter()
            .position(|v| {
                v.as_str()
                    .is_some_and(|s| s.contains("/h5p/editor/scripts/h5peditor.js?"))
            })
            .expect("h5peditor.js present");
        let lang_pos = js_assets
            .iter()
            .position(|v| {
                v.as_str()
                    .is_some_and(|s| s.contains(&format!("/h5p/editor/{expected_file}?")))
            })
            .expect("language file present in editor.assets.js");
        assert_eq!(
            lang_pos,
            h5peditor_pos + 1,
            "lang={query_lang}: language file must follow scripts/h5peditor.js directly"
        );
    }
}

#[test]
fn l10n_loader_supports_disk_overrides_and_builtin_en_de_fr_es() {
    // Built-in EN/DE/FR/ES metadata & copyright semantics preserve options & localize labels
    assert_eq!(
        default_copyright_semantics(None, "de")["label"].as_str(),
        Some("Urheberrechtsangaben")
    );
    assert_eq!(
        default_metadata_semantics(None, "fr")[0]["label"].as_str(),
        Some("Titre")
    );
    assert_eq!(
        default_metadata_semantics(None, "es")[0]["label"].as_str(),
        Some("Título")
    );

    // Disk override in assets/h5p/l10n/<lang>.json takes precedence
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("it.json"),
        serde_json::to_vec(&json!({
            "client": { "fullscreen": "Schermo intero" },
            "copyrightSemantics": { "name": "copyright", "label": "Informazioni sul copyright" },
            "metadataSemantics": [{ "name": "title", "label": "Titolo" }]
        }))
        .unwrap(),
    )
    .unwrap();

    let it_client = default_client_l10n(Some(tmp.path()), "it-IT");
    assert_eq!(it_client["fullscreen"].as_str(), Some("Schermo intero"));
    // Unspecified keys fall back to English cleanly
    assert_eq!(it_client["close"].as_str(), Some("Close"));
    assert_eq!(
        default_copyright_semantics(Some(tmp.path()), "it")["label"].as_str(),
        Some("Informazioni sul copyright")
    );
    assert_eq!(
        default_metadata_semantics(Some(tmp.path()), "it")[0]["label"].as_str(),
        Some("Titolo")
    );
}
