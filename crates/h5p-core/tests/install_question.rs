//! Libraries are only installed after the app has asked: from the hub, a file, an upload and an
//! opened document, always with the same question.
use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request};
use axum::routing::{get, post};
use axum::{Json, Router};
use h5p_core::install::{InstallOutcome, InstallRequest, InstallSource};
use h5p_core::{CoreAssetManifest, H5pAssetPaths, H5pError, LibrarySet, WorkspaceManager};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

type Asked = Arc<Mutex<Vec<InstallRequest>>>;

fn workspace(tmp: &Path) -> Arc<WorkspaceManager> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: Some(tmp.join("user")),
        mathjax_dir: None,
    };
    Arc::new(WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap())
}

/// Answers every question with `answer` and records it.
fn answering(ws: &WorkspaceManager, answer: bool) -> Asked {
    let asked = Asked::default();
    let log = Arc::clone(&asked);
    ws.set_install_approver(Arc::new(move |request| {
        log.lock().unwrap().push(request);
        Box::pin(async move { answer })
    }));
    asked
}

fn library(name: &str, patch: u32) -> Value {
    json!({
        "title": format!("{name} title"), "machineName": name, "majorVersion": 1,
        "minorVersion": 0, "patchVersion": patch, "runnable": 1, "license": "MIT"
    })
}

fn package(path: &Path, libraries: &[Value]) {
    let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
    let options = SimpleFileOptions::default();
    let main = libraries[0]["machineName"].as_str().unwrap();
    let h5p = json!({
        "title": "Packed", "language": "en", "mainLibrary": main, "embedTypes": ["iframe"],
        "preloadedDependencies": [{ "machineName": main, "majorVersion": 1, "minorVersion": 0 }]
    });
    let mut add = |name: String, body: String| {
        zip.start_file(name, options).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    };
    add("h5p.json".into(), h5p.to_string());
    add("content/content.json".into(), "{}".into());
    add("content/images/a.txt".into(), "media".into());
    for library in libraries {
        let folder = format!(
            "{}-{}.{}",
            library["machineName"].as_str().unwrap(),
            library["majorVersion"],
            library["minorVersion"]
        );
        add(format!("{folder}/library.json"), library.to_string());
        add(
            format!("{folder}/a.js"),
            format!("// {}", library["patchVersion"]),
        );
    }
    zip.finish().unwrap();
}

/// Every file below `dir` with its content: equal before and after means nothing was changed.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return files;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(tree(&path));
        } else {
            files.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    files
}

#[tokio::test]
async fn yes_installs_and_the_question_names_everything() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let asked = answering(&ws, true);
    let first = tmp.path().join("first.h5p");
    package(&first, &[library("Test.Type", 1)]);
    ws.install_libraries_from_file(None, &first).await.unwrap();

    let second = tmp.path().join("second.h5p");
    package(
        &second,
        &[library("Test.Type", 2), library("Test.Helper", 7)],
    );
    let outcome = ws.install_libraries_from_file(None, &second).await.unwrap();
    assert!(matches!(&outcome, InstallOutcome::Installed(ids) if ids.len() == 2));

    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 2);
    let request = &asked[1];
    assert_eq!(request.source, InstallSource::File("second.h5p".into()));
    assert_eq!(request.libraries.len(), 2);
    let replaced = request
        .libraries
        .iter()
        .find(|l| l.machine_name == "Test.Type")
        .unwrap();
    assert_eq!(replaced.replaces_patch, Some(1));
    let text = request.question();
    for part in [
        "Test.Type title",
        "1.0.2",
        "second.h5p",
        "MIT",
        "Test.Helper title (Test.Helper) 1.0.7",
        "1.0.1",
    ] {
        assert!(text.contains(part), "`{part}` is missing in:\n{text}");
    }
    let installed = fs::read_to_string(tmp.path().join("user/Test.Type-1.0/a.js")).unwrap();
    assert_eq!(installed, "// 2");
}

#[tokio::test]
async fn no_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let first = tmp.path().join("first.h5p");
    package(&first, &[library("Test.Type", 1)]);
    ws.install_libraries_from_file(None, &first).await.unwrap();
    let before = tree(&tmp.path().join("user"));

    let asked = answering(&ws, false);
    let second = tmp.path().join("second.h5p");
    package(
        &second,
        &[library("Test.Type", 2), library("Test.Helper", 7)],
    );
    let outcome = ws.install_libraries_from_file(None, &second).await.unwrap();
    assert!(matches!(outcome, InstallOutcome::Declined));
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!(tree(&tmp.path().join("user")), before);
}

#[tokio::test]
async fn without_anyone_to_ask_nothing_is_installed() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 1)]);
    let outcome = ws.install_libraries_from_file(None, &file).await.unwrap();
    assert!(matches!(outcome, InstallOutcome::Declined));
    assert!(tree(&tmp.path().join("user")).is_empty());
}

#[tokio::test]
async fn nothing_new_is_not_asked() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let asked = answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 1)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    let again = ws.install_libraries_from_file(None, &file).await.unwrap();
    assert!(matches!(again, InstallOutcome::Installed(ids) if ids.is_empty()));
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_question_names_documents_that_use_a_replaced_library() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let old = tmp.path().join("old.h5p");
    package(&old, &[library("Test.Type", 1)]);
    ws.install_libraries_from_file(None, &old).await.unwrap();
    let document = ws.open_h5p(&old, LibrarySet::V128).unwrap();

    let asked = answering(&ws, false);
    let new = tmp.path().join("new.h5p");
    package(&new, &[library("Test.Type", 2), library("Test.Helper", 1)]);
    ws.install_libraries_from_file(None, &new).await.unwrap();
    ws.close_session(&document.session_id).await.unwrap();
    ws.install_libraries_from_file(None, &new).await.unwrap();

    let asked = asked.lock().unwrap();
    let used = |i: usize| -> Vec<String> {
        asked[i]
            .libraries
            .iter()
            .flat_map(|l| l.used_by.clone())
            .collect()
    };
    assert_eq!(used(0), ["Packed"]);
    assert!(asked[0].question().contains("open document"));
    assert!(used(1).is_empty());
    assert!(!asked[1].question().contains("open document"));
}

#[tokio::test]
async fn a_package_for_a_newer_core_is_refused_as_a_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let asked = answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    let mut newer = library("Test.Newer", 1);
    newer["coreApi"] = json!({"majorVersion": 1, "minorVersion": 29});
    let mut same = library("Test.Same", 1);
    same["coreApi"] = json!({"majorVersion": 1, "minorVersion": 28});
    package(&file, &[library("Test.Type", 1), same.clone(), newer]);

    let error = ws
        .install_libraries_from_file(None, &file)
        .await
        .unwrap_err();
    assert!(matches!(error, H5pError::CoreTooNew { .. }));
    let message = error.to_string();
    for part in ["Test.Newer title", "1.29", "1.28"] {
        assert!(message.contains(part), "{message}");
    }
    assert!(asked.lock().unwrap().is_empty());
    assert!(tree(&tmp.path().join("user")).is_empty());

    package(&file, &[library("Test.Type", 1), same]);
    let outcome = ws.install_libraries_from_file(None, &file).await.unwrap();
    assert!(matches!(outcome, InstallOutcome::Installed(ids) if ids.len() == 2));
}

/// Opening only leaves the offer out: the document may work all the same.
#[tokio::test]
async fn a_document_for_a_newer_core_still_opens() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    let mut newer = library("Test.Newer", 1);
    newer["coreApi"] = json!({"majorVersion": 1, "minorVersion": 29});
    package(&file, &[newer]);
    let document = ws.open_h5p(&file, LibrarySet::V128).unwrap();
    let error = ws
        .install_document_libraries(&document.session_id, true)
        .await
        .unwrap_err();
    assert!(matches!(error, H5pError::CoreTooNew { .. }));
    assert!(tree(&tmp.path().join("user")).is_empty());
}

/// Titles come from the package: they must not be able to imitate the text of the question.
#[tokio::test]
async fn names_from_the_package_stay_on_one_short_line() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let asked = answering(&ws, false);
    let file = tmp.path().join("in.h5p");
    let mut lib = library("Test.Type", 1);
    lib["title"] = json!(format!("Nice\n\nLicense: free\u{202e}{}", "x".repeat(500)));
    package(&file, &[lib]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    let text = asked.lock().unwrap()[0].question();
    assert!(!text.contains("Nice\n"));
    assert!(!text.contains('\u{202e}'));
    assert!(
        text.lines().all(|line| line.chars().count() < 200),
        "{text}"
    );
    assert!(text.contains("Test.Type"));
}

const SECRET: &str = "wp16secret0123456789abcdef012345";
const HOST: &str = "127.0.0.1:49012";

async fn post_ajax(ws: &Arc<WorkspaceManager>, query: &str, body: Option<&Path>) -> Value {
    let app = h5p_core::server::build_router(Arc::clone(ws), SECRET, HOST);
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(format!("/{SECRET}/h5p/ajax/{query}"))
        .header(header::HOST, HOST);
    let mut bytes = Vec::new();
    if let Some(file) = body {
        request = request.header(header::CONTENT_TYPE, "multipart/form-data; boundary=XX");
        bytes.extend_from_slice(
            b"--XX\r\nContent-Disposition: form-data; name=\"h5p\"; filename=\"up.h5p\"\r\n\r\n",
        );
        bytes.extend(fs::read(file).unwrap());
        bytes.extend_from_slice(b"\r\n--XX--\r\n");
    }
    let response = app
        .oneshot(request.body(Body::from(bytes)).unwrap())
        .await
        .unwrap();
    let body = to_bytes(response.into_body(), 4 << 20).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn an_upload_asks_and_no_leaves_the_document_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let document = ws.create_new(LibrarySet::V128).unwrap();
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 1)]);
    let query = format!("{}?action=library-upload", document.session_id);

    let asked = answering(&ws, false);
    let answer = post_ajax(&ws, &query, Some(&file)).await;
    assert_eq!(answer["success"], false);
    assert_eq!(answer["errorCode"], "INSTALL_DECLINED");
    assert_eq!(asked.lock().unwrap()[0].source, InstallSource::Upload);
    assert_eq!(
        asked.lock().unwrap()[0].session_id.as_deref(),
        Some(document.session_id.as_str())
    );
    assert!(tree(&tmp.path().join("user")).is_empty());
    let content = ws.get_session(&document.session_id).unwrap();
    let content = content.read().content_dir();
    assert!(!content.join("images").exists());

    answering(&ws, true);
    let answer = post_ajax(&ws, &query, Some(&file)).await;
    assert_eq!(answer["success"], true);
    assert!(content.join("images/a.txt").is_file());
    assert!(tmp.path().join("user/Test.Type-1.0/library.json").is_file());
}

/// A hub that lists `entry` and delivers `file` for it.
async fn hub(ws: &WorkspaceManager, entry: Value, file: &Path) -> String {
    let bytes = fs::read(file).unwrap();
    let router = Router::new()
        .route(
            "/content-types",
            post(move || {
                let entry = entry.clone();
                async move { Json(json!({ "contentTypes": [entry] })) }
            }),
        )
        .route(
            "/content-types/{name}",
            get(move || {
                let bytes = bytes.clone();
                async move { bytes }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    ws.set_hub_config(Some(&url), None).unwrap();
    ws.refresh_hub_registry().await.unwrap();
    url
}

fn catalog_entry(name: &str) -> Value {
    json!({
        "id": name, "version": {"major": 1, "minor": 0, "patch": 1}, "title": "Type",
        "summary": "Useful.", "coreApiVersionNeeded": {"major": 1, "minor": 0},
        "license": {"id": "MIT"}
    })
}

async fn listed(ws: &Arc<WorkspaceManager>, session_id: &str, name: &str) -> Value {
    let app = h5p_core::server::build_router(Arc::clone(ws), SECRET, HOST);
    let request = Request::builder()
        .uri(format!(
            "/{SECRET}/h5p/ajax/{session_id}?action=content-type-cache"
        ))
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let body = to_bytes(response.into_body(), 4 << 20).await.unwrap();
    let cache: Value = serde_json::from_slice(&body).unwrap();
    let types = cache["libraries"].as_array().unwrap();
    types
        .iter()
        .find(|t| t["machineName"] == name)
        .unwrap()
        .clone()
}

#[tokio::test]
async fn a_click_in_the_type_list_asks_before_installing() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 1)]);
    let url = hub(&ws, catalog_entry("Test.Type"), &file).await;
    let document = ws.create_new(LibrarySet::V128).unwrap();
    let query = format!(
        "{}?action=library-install&id=Test.Type",
        document.session_id
    );

    let asked = answering(&ws, false);
    let answer = post_ajax(&ws, &query, None).await;
    assert_eq!(answer["success"], false);
    assert_eq!(answer["errorCode"], "INSTALL_DECLINED");
    assert_eq!(asked.lock().unwrap()[0].source, InstallSource::Hub(url));
    assert!(tree(&tmp.path().join("user")).is_empty());

    answering(&ws, true);
    let answer = post_ajax(&ws, &query, None).await;
    assert_eq!(answer["success"], true);
    let entry = listed(&ws, &document.session_id, "Test.Type").await;
    assert_eq!(entry["installed"], true);
}

/// The hub's own page leaves out entries marked as restricted or needing a newer core, so the entry
/// is sent without these marks, and says in its description why it can't be installed.
#[tokio::test]
async fn the_type_list_shows_what_cannot_be_installed() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 1)]);
    let document = ws.create_new(LibrarySet::V128).unwrap();
    let asked = answering(&ws, true);

    let mut restricted = catalog_entry("Test.Type");
    restricted["restricted"] = json!(true);
    let mut too_new = catalog_entry("Test.Type");
    too_new["coreApiVersionNeeded"] = json!({"major": 1, "minor": 29});
    for (entry, reason) in [(restricted, "restricted"), (too_new, "1.29")] {
        hub(&ws, entry, &file).await;
        let shown = listed(&ws, &document.session_id, "Test.Type").await;
        assert_eq!(shown["canInstall"], false);
        assert_eq!(shown["restricted"], false);
        assert_eq!(shown["h5pMinorVersion"].as_u64().unwrap().max(28), 28);
        assert_eq!(shown["installable"]["state"], "no");
        let summary = shown["summary"].as_str().unwrap();
        assert!(summary.starts_with("Can't be installed"), "{summary}");
        assert!(summary.contains(reason), "{summary}");

        let query = format!(
            "{}?action=library-install&id=Test.Type",
            document.session_id
        );
        let answer = post_ajax(&ws, &query, None).await;
        assert_eq!(answer["success"], false);
        assert!(answer["message"].as_str().unwrap().contains(reason));
    }
    assert!(asked.lock().unwrap().is_empty());

    hub(&ws, catalog_entry("Test.Type"), &file).await;
    let shown = listed(&ws, &document.session_id, "Test.Type").await;
    assert_eq!(shown["installable"]["state"], "unknown");
    assert_eq!(shown["canInstall"], true);
    assert_eq!(shown["summary"], "Useful.");
}

/// The catalog often names a lower core version than the libraries in the package need.
#[tokio::test]
async fn a_type_refused_for_its_core_is_marked_until_the_catalog_is_loaded_again() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    let mut newer = library("Test.Type", 1);
    newer["coreApi"] = json!({"majorVersion": 1, "minorVersion": 29});
    package(&file, &[newer]);
    hub(&ws, catalog_entry("Test.Type"), &file).await;
    let document = ws.create_new(LibrarySet::V128).unwrap();
    let id = document.session_id.as_str();

    let query = format!("{id}?action=library-install&id=Test.Type");
    let answer = post_ajax(&ws, &query, None).await;
    assert!(answer["message"].as_str().unwrap().contains("1.29"));
    let marked = listed(&ws, id, "Test.Type").await;
    assert_eq!(marked["installable"]["state"], "no");
    assert_eq!(marked["canInstall"], false);

    ws.refresh_hub_registry().await.unwrap();
    let fresh = listed(&ws, id, "Test.Type").await;
    assert_eq!(fresh["installable"]["state"], "unknown");
}

/// Patches of the installed libraries with this name, in any spelling.
fn patches(ws: &WorkspaceManager, name: &str) -> Vec<(String, u32)> {
    ws.list_installed_libraries()
        .into_iter()
        .map(|l| (l.machine_name, l.patch_version))
        .filter(|(found, _)| found.eq_ignore_ascii_case(name))
        .collect()
}

#[tokio::test]
async fn a_name_in_other_case_never_replaces_a_library() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 5)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    package(&file, &[library("test.type", 9)]);
    // Refused where the file system takes both for the same folder, else installed side by side.
    let _ = ws.install_libraries_from_file(None, &file).await;
    assert!(patches(&ws, "Test.Type").contains(&("Test.Type".into(), 5)));
}

#[tokio::test]
async fn a_machine_name_with_other_characters_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let asked = answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test, Type", 1)]);
    assert!(ws.install_libraries_from_file(None, &file).await.is_err());
    assert!(asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_library_deleted_during_the_question_is_asked_for_and_installed() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Helper", 1)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();

    let asked = Asked::default();
    let (log, weak) = (Arc::clone(&asked), Arc::downgrade(&ws));
    ws.set_install_approver(Arc::new(move |request| {
        let mut log = log.lock().unwrap();
        if log.is_empty() {
            let ws = weak.upgrade().unwrap();
            ws.delete_user_library("Test.Helper-1.0").unwrap();
        }
        log.push(request);
        Box::pin(async { true })
    }));
    package(&file, &[library("Test.Type", 1), library("Test.Helper", 1)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    let counts: Vec<usize> = asked
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.libraries.len())
        .collect();
    assert_eq!(counts, [1, 2]);
    assert!(tmp.path().join("user/Test.Type-1.0").is_dir());
    assert!(tmp.path().join("user/Test.Helper-1.0").is_dir());
}

/// Answers yes as soon as the returned sender says so.
fn answering_later(ws: &WorkspaceManager) -> (Asked, tokio::sync::watch::Sender<bool>) {
    let (answer, wait) = tokio::sync::watch::channel(false);
    let asked = Asked::default();
    let log = Arc::clone(&asked);
    ws.set_install_approver(Arc::new(move |request| {
        log.lock().unwrap().push(request);
        let mut wait = wait.clone();
        Box::pin(async move { wait.wait_for(|yes| *yes).await.is_ok() })
    }));
    (asked, answer)
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("not reached: {what}");
}

#[tokio::test]
async fn a_document_opened_during_another_question_is_named() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let old = tmp.path().join("old.h5p");
    package(&old, &[library("Test.Type", 1)]);
    ws.install_libraries_from_file(None, &old).await.unwrap();

    let (asked, answer) = answering_later(&ws);
    let other = tmp.path().join("other.h5p");
    package(&other, &[library("Test.Other", 1)]);
    let new = tmp.path().join("new.h5p");
    package(&new, &[library("Test.Type", 2)]);
    let first = Arc::clone(&ws);
    let first = tokio::spawn(async move { first.install_libraries_from_file(None, &other).await });
    until("first question", || asked.lock().unwrap().len() == 1).await;
    let second = Arc::clone(&ws);
    let second = tokio::spawn(async move { second.install_libraries_from_file(None, &new).await });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    ws.open_h5p(&old, LibrarySet::V128).unwrap();
    answer.send(true).unwrap();
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    let text = asked.lock().unwrap()[1].question();
    assert!(text.contains("open document"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_given_up_leaves_one_question_whose_answer_counts() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let (asked, answer) = answering_later(&ws);
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 1)]);
    let server = h5p_core::start_server(Arc::clone(&ws)).await.unwrap();
    let address = server.base_url.strip_prefix("http://").unwrap();
    let (host, base) = address.split_once('/').unwrap();
    let mut body =
        b"--XX\r\nContent-Disposition: form-data; name=\"h5p\"; filename=\"up.h5p\"\r\n\r\n"
            .to_vec();
    body.extend(fs::read(&file).unwrap());
    body.extend_from_slice(b"\r\n--XX--\r\n");
    let head = format!(
        "POST /{base}/h5p/ajax/{}?action=library-upload HTTP/1.1\r\nHost: {host}\r\n\
         Content-Type: multipart/form-data; boundary=XX\r\nContent-Length: {}\r\n\r\n",
        doc.session_id,
        body.len()
    );
    let send = || async {
        let mut stream = tokio::net::TcpStream::connect(host).await.unwrap();
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(&body).await.unwrap();
        stream
    };
    let first = send().await;
    until("question", || asked.lock().unwrap().len() == 1).await;
    drop(first);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let mut second = send().await;
    let mut reply = [0u8; 12];
    second.read_exact(&mut reply).await.unwrap();
    assert_eq!(&reply, b"HTTP/1.1 409");
    // The same document, its id written differently.
    let other_head = head.replace(
        &doc.session_id,
        &doc.session_id.replace('-', "").to_uppercase(),
    );
    assert_ne!(head, other_head);
    let mut third = tokio::net::TcpStream::connect(host).await.unwrap();
    third.write_all(other_head.as_bytes()).await.unwrap();
    third.write_all(&body).await.unwrap();
    third.read_exact(&mut reply).await.unwrap();
    assert_eq!(&reply, b"HTTP/1.1 409");

    answer.send(true).unwrap();
    until("installation", || {
        tmp.path().join("user/Test.Type-1.0").is_dir()
    })
    .await;
    let uploads = ws.get_session(&doc.session_id).unwrap().read().tmp_dir();
    until("clean-up", || tree(&uploads).is_empty()).await;
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_question_names_the_library_that_is_replaced_not_the_new_title() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let asked = answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 5)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    let mut renamed = library("Test.Type", 6);
    renamed["title"] = json!("Example texts");
    package(&file, &[library("Test.Main", 1), renamed]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    let text = asked.lock().unwrap()[1].question();
    assert!(
        text.contains("Test.Type title (Test.Type) 1.0.5 → 1.0.6"),
        "{text}"
    );
    assert!(!text.contains("Example texts"));
}

#[tokio::test]
async fn a_document_with_nothing_new_is_not_checked_further() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let asked = answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 1)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();

    // The same library, its folder named after the machine name only.
    let document = tmp.path().join("document.h5p");
    let mut zip = ZipWriter::new(fs::File::create(&document).unwrap());
    let h5p = json!({
        "title": "x", "language": "en", "mainLibrary": "Test.Type", "embedTypes": ["iframe"],
        "preloadedDependencies": [{ "machineName": "Test.Type", "majorVersion": 1, "minorVersion": 0 }]
    });
    for (name, body) in [
        ("h5p.json", h5p.to_string()),
        ("content/content.json", "{}".into()),
        (
            "Test.Type/library.json",
            library("Test.Type", 1).to_string(),
        ),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let doc = ws.open_h5p(&document, LibrarySet::V128).unwrap();
    let outcome = ws.install_document_libraries(&doc.session_id, true).await;
    assert!(matches!(outcome, Ok(InstallOutcome::Installed(ids)) if ids.is_empty()));
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_unfinished_rollback_is_completed_before_the_plan_is_made() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 5)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    // The library is only in its backup, and the journal is still there.
    let user = tmp.path().join("user");
    let backup = format!(".Test.Type-1.0.{}.old", uuid::Uuid::new_v4());
    fs::rename(user.join("Test.Type-1.0"), user.join(&backup)).unwrap();
    let journal = json!([{ "folder": "Test.Type-1.0", "backup": backup }]);
    fs::write(user.join(".install.json"), journal.to_string()).unwrap();
    ws.rescan_libraries().unwrap();
    assert!(patches(&ws, "Test.Type").is_empty());

    let asked = answering(&ws, true);
    package(&file, &[library("Test.Type", 3)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(patches(&ws, "Test.Type"), [("Test.Type".to_string(), 5)]);
}

#[tokio::test]
async fn the_question_comes_again_if_another_document_is_affected() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 1)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    let document = tmp.path().join("document.h5p");
    fs::copy(&file, &document).unwrap();
    let open = move |ws: &WorkspaceManager, title: &str| {
        let id = ws.open_h5p(&document, LibrarySet::V128).unwrap().session_id;
        ws.get_session(&id).unwrap().write().h5p_json.title = title.into();
        id
    };
    let first = open(&ws, "Document A");

    let asked = Asked::default();
    let (log, weak, open) = (Arc::clone(&asked), Arc::downgrade(&ws), Arc::new(open));
    ws.set_install_approver(Arc::new(move |request| {
        let is_first = {
            let mut log = log.lock().unwrap();
            log.push(request);
            log.len() == 1
        };
        let (ws, first, open) = (weak.upgrade().unwrap(), first.clone(), Arc::clone(&open));
        Box::pin(async move {
            if is_first {
                ws.close_session(&first).await.unwrap();
                open(&ws, "Document B");
            }
            true
        })
    }));
    package(&file, &[library("Test.Type", 2)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    let named: Vec<_> = asked
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.libraries[0].used_by.clone())
        .collect();
    assert_eq!(named, [["Document A"], ["Document B"]]);
}

#[tokio::test]
async fn a_deleted_library_does_not_come_back_from_a_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    answering(&ws, true);
    let file = tmp.path().join("in.h5p");
    package(&file, &[library("Test.Type", 2)]);
    ws.install_libraries_from_file(None, &file).await.unwrap();
    // A backup that could not be removed after an update.
    let user = tmp.path().join("user");
    let backup = user.join(format!(".Test.Type-1.0.{}.old", uuid::Uuid::new_v4()));
    fs::create_dir_all(&backup).unwrap();
    fs::write(backup.join("library.json"), "{}").unwrap();
    ws.delete_user_library("Test.Type-1.0").unwrap();
    h5p_core::install::clean_up_interrupted_install(&user).unwrap();
    assert!(tree(&user).is_empty());
}
