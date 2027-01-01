use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use h5p_core::types::LibraryDependency;
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;
use zip::ZipArchive;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("h5p-core crate should live under crates/h5p-core")
        .to_path_buf()
}

fn real_workspace_and_fixture(fixture_name: &str) -> (Arc<WorkspaceManager>, PathBuf) {
    let root = repo_root();
    let assets_root = std::env::var("H5P_STUDIO_ASSETS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root.join("assets/h5p"));
    let fixture = root.join("tests/fixtures").join(fixture_name);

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

    let paths = H5pAssetPaths::discover(&[assets_root], None).expect("assets discovered");
    let manifest = CoreAssetManifest::embedded_v128().expect("manifest should parse");
    let ws = Arc::new(WorkspaceManager::new(paths, manifest).expect("workspace init"));
    (ws, fixture)
}

const SMOKE_SECRET: &str = "smokesecret0123456789abcdef01234";
const SMOKE_HOST: &str = "127.0.0.1:44444";

async fn get_bytes(app: &Router, uri: &str) -> (StatusCode, Vec<u8>) {
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::HOST, SMOKE_HOST)
        .body(Body::empty())
        .unwrap_or_else(|e| panic!("invalid request URI `{uri}`: {e}"));
    let res = app.clone().oneshot(req).await.expect("router oneshot");
    let status = res.status();
    let body = to_bytes(res.into_body(), 32 * 1024 * 1024)
        .await
        .expect("read response body")
        .to_vec();
    (status, body)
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
    let start = html
        .find(marker)
        .expect("window.H5PIntegration assignment missing")
        + marker.len();
    let rest = &html[start..];
    // JSON object ends right before `;window.__H5P_STUDIO_INIT__=` or `;</script>`
    let end = rest
        .find(";window.__H5P_STUDIO_INIT__=")
        .or_else(|| rest.find(";</script>"))
        .expect("end of H5PIntegration JSON missing");
    let unescaped = rest[..end].replace("<\\/", "</");
    serde_json::from_str(&unescaped).expect("valid H5PIntegration JSON")
}

fn collect_json_string_array(val: Option<&Value>, out: &mut BTreeSet<String>) {
    if let Some(arr) = val.and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(s) = item.as_str() {
                out.insert(s.to_string());
            }
        }
    }
}

fn list_zip_content_files(archive_path: &Path) -> BTreeSet<String> {
    let f = File::open(archive_path).expect("open zip");
    let mut zip = ZipArchive::new(f).expect("read zip");
    let mut files = BTreeSet::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).expect("zip entry");
        if !entry.is_dir() && entry.name().starts_with("content/") {
            files.insert(entry.name().to_string());
        }
    }
    files
}

fn format_dep_set(deps: &[LibraryDependency]) -> BTreeSet<String> {
    deps.iter().map(|d| d.id().folder_name()).collect()
}

/// The libraries that the given ones require, directly or through others, in the versions the open
/// document uses. A package can list fewer than its own (newer) libraries require.
fn required_libraries(
    ws: &WorkspaceManager,
    session_id: &str,
    deps: &[LibraryDependency],
) -> BTreeSet<String> {
    let session = ws.get_session(session_id).unwrap();
    let view = session.read().library_view.clone();
    let mut required = BTreeSet::new();
    let mut open: Vec<_> = deps.iter().map(LibraryDependency::id).collect();
    while let Some(id) = open.pop() {
        for dep in view
            .get(&id)
            .iter()
            .flat_map(|lib| &lib.meta.preloaded_dependencies)
        {
            if required.insert(dep.id().folder_name()) {
                open.push(dep.id());
            }
        }
    }
    required
}

/// Collects the `"library": "Name X.Y"` values anywhere in the content parameters, as folder names
/// (`Name-X.Y`).
fn used_libraries(params: &Value, out: &mut BTreeSet<String>) {
    match params {
        Value::Object(map) => {
            for (key, val) in map {
                match (key.as_str(), val) {
                    ("library", Value::String(s)) if s.contains(' ') => {
                        out.insert(s.replace(' ', "-"));
                    }
                    _ => used_libraries(val, out),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|v| used_libraries(v, out)),
        _ => {}
    }
}

/// Checks `preloadedDependencies` after a save. Saving recomputes them from the content (main
/// library, every library used in the content, their preloaded dependency closure, plus add-ons
/// such as H5P.MathDisplay), so libraries that the original h5p.json lists but the content never
/// uses are legitimately dropped (e.g. H5P.TrueFalse in TEST_M01_Quiz.h5p: it is only an option in
/// the Question Set editor, not in the content). The saved set must therefore (a) contain the main
/// library, (b) contain every library used in the content, and (c) add nothing beyond the original
/// set and add-ons.
fn check_saved_dependencies(
    orig: &BTreeSet<String>,
    saved: &BTreeSet<String>,
    main_folder: &str,
    content: &Value,
    required: &BTreeSet<String>,
) -> Vec<String> {
    let mut failures = Vec::new();
    if !saved.contains(main_folder) {
        failures.push(format!(
            "saved preloadedDependencies lack the main library `{main_folder}`: {saved:?}"
        ));
    }
    let mut used = BTreeSet::new();
    used_libraries(content, &mut used);
    for lib in &used {
        if !saved.contains(lib) {
            failures.push(format!(
                "saved preloadedDependencies lack `{lib}`, which the content uses: {saved:?}"
            ));
        }
    }
    for lib in saved.difference(orig) {
        if !lib.starts_with("H5P.MathDisplay-") && !required.contains(lib) {
            failures.push(format!(
                "saved preloadedDependencies add `{lib}`, which is neither in the original, nor required by its libraries, nor an add-on"
            ));
        }
    }
    failures
}

async fn check_player_and_editor(
    app: &Router,
    sid: &str,
    fixture_name: &str,
    lib_set: LibrarySet,
    failures: &mut Vec<String>,
) {
    let expected_prefix = format!("/{SMOKE_SECRET}/");
    let (p_status, p_bytes) = get_bytes(app, &format!("/{SMOKE_SECRET}/view/player/{sid}")).await;
    let mut player_urls = BTreeSet::new();
    if p_status != StatusCode::OK {
        failures.push(format!("player page: expected 200, got {p_status}"));
    } else {
        let html = String::from_utf8(p_bytes).expect("player html utf8");
        for u in extract_attr_urls(&html, "href=\"") {
            player_urls.insert(u);
        }
        for u in extract_attr_urls(&html, "src=\"") {
            player_urls.insert(u);
        }
        let integration = extract_h5p_integration(&html);
        collect_json_string_array(integration.pointer("/core/styles"), &mut player_urls);
        collect_json_string_array(integration.pointer("/core/scripts"), &mut player_urls);
        let content_key = format!("cid-{sid}");
        if let Some(c) = integration
            .get("contents")
            .and_then(|m| m.get(&content_key))
        {
            collect_json_string_array(c.get("styles"), &mut player_urls);
            collect_json_string_array(c.get("scripts"), &mut player_urls);
            if let Some(resolved_lib) = c.get("library").and_then(|v| v.as_str()) {
                println!(
                    "[SMOKE] {fixture_name} ({lib_set:?}) player resolved library: {resolved_lib}"
                );
            }
        } else {
            failures.push(format!(
                "player H5PIntegration missing contents.{content_key}"
            ));
        }
        for url in &player_urls {
            if !url.starts_with(&expected_prefix) {
                failures.push(format!("player URL missing secret prefix: `{url}`"));
            }
            let (st, _) = get_bytes(app, url).await;
            if st != StatusCode::OK {
                failures.push(format!("player asset `{url}`: expected 200, got {st}"));
            }
        }
    }
    println!(
        "[SMOKE] {fixture_name} ({lib_set:?}) player URLs checked: {}",
        player_urls.len()
    );

    let (e_status, e_bytes) = get_bytes(app, &format!("/{SMOKE_SECRET}/view/editor/{sid}")).await;
    let mut editor_urls = BTreeSet::new();
    if e_status != StatusCode::OK {
        failures.push(format!("editor page: expected 200, got {e_status}"));
    } else {
        let html = String::from_utf8(e_bytes).expect("editor html utf8");
        for u in extract_attr_urls(&html, "href=\"") {
            editor_urls.insert(u);
        }
        for u in extract_attr_urls(&html, "src=\"") {
            editor_urls.insert(u);
        }
        let integration = extract_h5p_integration(&html);
        collect_json_string_array(integration.pointer("/editor/assets/css"), &mut editor_urls);
        collect_json_string_array(integration.pointer("/editor/assets/js"), &mut editor_urls);
        for url in &editor_urls {
            if !url.starts_with(&expected_prefix) {
                failures.push(format!("editor URL missing secret prefix: `{url}`"));
            }
            let (st, _) = get_bytes(app, url).await;
            if st != StatusCode::OK {
                failures.push(format!("editor asset `{url}`: expected 200, got {st}"));
            }
        }
    }
    println!(
        "[SMOKE] {fixture_name} ({lib_set:?}) editor URLs checked: {}",
        editor_urls.len()
    );
}

async fn run_fixture_smoke(fixture_name: &str, lib_set: LibrarySet) {
    let (ws, fixture_path) = real_workspace_and_fixture(fixture_name);
    let app = h5p_core::server::build_router(ws.clone(), SMOKE_SECRET, SMOKE_HOST);
    let mut failures: Vec<String> = Vec::new();

    // 1. Open package
    let summary = ws
        .open_h5p(&fixture_path, lib_set)
        .unwrap_or_else(|e| panic!("[{fixture_name} | {lib_set:?}] open failed: {e}"));
    let sid = summary.session_id.clone();
    let (orig_h5p, orig_content) = {
        let s_arc = ws.get_session(&sid).unwrap();
        let s = s_arc.read();
        (s.h5p_json.clone(), s.content_json.clone())
    };
    let orig_main_id = orig_h5p
        .main_library_id()
        .expect("fixture h5p.json must have main library id");
    let orig_files = list_zip_content_files(&fixture_path);

    // 2 & 3. Player and Editor pages + every referenced asset URL
    check_player_and_editor(&app, &sid, fixture_name, lib_set, &mut failures).await;

    // 4. GET content-type-cache -> main library listed
    let (c_status, c_bytes) = get_bytes(
        &app,
        &format!("/{SMOKE_SECRET}/h5p/ajax/{sid}?action=content-type-cache"),
    )
    .await;
    if c_status != StatusCode::OK {
        failures.push(format!("content-type-cache: expected 200, got {c_status}"));
    } else {
        let cache_json: Value = serde_json::from_slice(&c_bytes).expect("cache json");
        let listed = cache_json
            .get("libraries")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter().any(|item| {
                    item.get("machineName").and_then(|v| v.as_str())
                        == Some(orig_h5p.main_library.as_str())
                })
            })
            .unwrap_or(false);
        if !listed {
            failures.push(format!(
                "content-type-cache: mainLibrary `{}` not listed",
                orig_h5p.main_library
            ));
        }
    }

    // 5. GET action=libraries for main library + fetch javascript & css URLs
    let lib_uri = format!(
        "/{SMOKE_SECRET}/h5p/ajax/{sid}?action=libraries&machineName={}&majorVersion={}&minorVersion={}&language=en",
        orig_main_id.machine_name, orig_main_id.major_version, orig_main_id.minor_version
    );
    let (l_status, l_bytes) = get_bytes(&app, &lib_uri).await;
    let mut lib_asset_urls = BTreeSet::new();
    if l_status != StatusCode::OK {
        failures.push(format!(
            "action=libraries `{lib_uri}`: expected 200, got {l_status}"
        ));
    } else {
        let lib_json: Value = serde_json::from_slice(&l_bytes).expect("library ajax json");
        let res_major = lib_json.pointer("/version/major").and_then(|v| v.as_u64());
        let res_minor = lib_json.pointer("/version/minor").and_then(|v| v.as_u64());
        println!(
            "[SMOKE] {fixture_name} ({lib_set:?}) action=libraries requested {} -> resolved {:?}.{:?}",
            orig_main_id.ubername(),
            res_major,
            res_minor
        );
        collect_json_string_array(lib_json.get("javascript"), &mut lib_asset_urls);
        collect_json_string_array(lib_json.get("css"), &mut lib_asset_urls);
        for url in &lib_asset_urls {
            let (st, _) = get_bytes(&app, url).await;
            if st != StatusCode::OK {
                failures.push(format!(
                    "action=libraries asset `{url}`: expected 200, got {st}"
                ));
            }
        }
    }
    println!(
        "[SMOKE] {fixture_name} ({lib_set:?}) action=libraries asset URLs checked: {}",
        lib_asset_urls.len()
    );

    // 6. Save unchanged content to temp folder, re-open, and compare
    let tmp = tempfile::tempdir().unwrap();
    let saved_path = tmp.path().join(fixture_name);
    ws.save_session(
        &sid,
        SavePayload {
            main_library: orig_main_id.ubername(),
            params: orig_content.clone(),
            metadata: orig_h5p.to_editor_metadata(),
        },
        Some(saved_path.clone()),
    )
    .await
    .unwrap_or_else(|e| panic!("[{fixture_name} | {lib_set:?}] save failed: {e}"));

    let reopened = ws
        .open_h5p(&saved_path, lib_set)
        .unwrap_or_else(|e| panic!("[{fixture_name} | {lib_set:?}] reopen failed: {e}"));
    let (reopened_h5p, reopened_content) = {
        let s_arc = ws.get_session(&reopened.session_id).unwrap();
        let s = s_arc.read();
        (s.h5p_json.clone(), s.content_json.clone())
    };
    let saved_files = list_zip_content_files(&saved_path);

    if reopened_content != orig_content {
        failures.push("round-trip content.json mismatch".to_string());
    }
    if saved_files != orig_files {
        failures.push(format!(
            "round-trip content/ files mismatch: expected {orig_files:?}, got {saved_files:?}"
        ));
    }
    if reopened_h5p.main_library != orig_h5p.main_library {
        failures.push(format!(
            "round-trip mainLibrary mismatch: expected `{}`, got `{}`",
            orig_h5p.main_library, reopened_h5p.main_library
        ));
    }
    let orig_deps = format_dep_set(&orig_h5p.preloaded_dependencies);
    let saved_deps = format_dep_set(&reopened_h5p.preloaded_dependencies);
    println!(
        "[SMOKE] {fixture_name} ({lib_set:?}) preloadedDependencies orig={orig_deps:?} saved={saved_deps:?}"
    );
    failures.extend(check_saved_dependencies(
        &orig_deps,
        &saved_deps,
        &orig_h5p.main_library_id().unwrap().folder_name(),
        &orig_content,
        &required_libraries(&ws, &sid, &orig_h5p.preloaded_dependencies),
    ));

    assert!(
        failures.is_empty(),
        "[{fixture_name} | {lib_set:?}] smoke test failed:\n- {}",
        failures.join("\n- ")
    );
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn smoke_guess_the_answer_v128() {
    run_fixture_smoke("TEST_M01_Guess_1.h5p", LibrarySet::V128).await;
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn smoke_guess_the_answer_classic() {
    run_fixture_smoke("TEST_M01_Guess_1.h5p", LibrarySet::Classic).await;
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn smoke_blanks_v128() {
    run_fixture_smoke("TEST_M01_FillBlanks.h5p", LibrarySet::V128).await;
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn smoke_blanks_classic() {
    run_fixture_smoke("TEST_M01_FillBlanks.h5p", LibrarySet::Classic).await;
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn smoke_question_set_v128() {
    run_fixture_smoke("TEST_M01_Quiz.h5p", LibrarySet::V128).await;
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn smoke_question_set_classic() {
    run_fixture_smoke("TEST_M01_Quiz.h5p", LibrarySet::Classic).await;
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn smoke_slide_deck_v128() {
    run_fixture_smoke("TEST_M01_SlideDeck.h5p", LibrarySet::V128).await;
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn smoke_slide_deck_classic() {
    run_fixture_smoke("TEST_M01_SlideDeck.h5p", LibrarySet::Classic).await;
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn smoke_content_byte_range_returns_206() {
    let (ws, fixture_path) = real_workspace_and_fixture("TEST_M01_SlideDeck.h5p");
    let summary = ws
        .open_h5p(&fixture_path, LibrarySet::V128)
        .expect("open slide deck fixture");
    let app = h5p_core::server::build_router(ws, SMOKE_SECRET, SMOKE_HOST);

    let uri = format!(
        "/{SMOKE_SECRET}/h5p/content/{}/audios/audio-audio-9C6346B9.mp3",
        summary.session_id
    );
    let req = Request::builder()
        .method(Method::GET)
        .uri(&uri)
        .header(header::HOST, SMOKE_HOST)
        .header(header::RANGE, "bytes=0-99")
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.expect("range request");
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);

    let content_range = res
        .headers()
        .get(header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .expect("Content-Range header must be present");
    assert!(
        content_range.starts_with("bytes 0-99/"),
        "unexpected Content-Range header: {content_range}"
    );

    let body = to_bytes(res.into_body(), 1024 * 1024)
        .await
        .expect("read range body");
    assert_eq!(body.len(), 100);
}
