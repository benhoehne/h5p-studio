//! Libraries that ship with the app (`<assets>/bundled-libraries`), used unless the same or a newer
//! patch is installed. H5P.MathDisplay is there, because no content type depends on it and the H5P Hub does not
//! offer it: without it, formulas stay plain LaTeX after a fresh installation.

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use h5p_core::package::copy_dir_recursive;
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;

const SECRET: &str = "bundledsecret0123456789abcdef012";
const HOST: &str = "127.0.0.1:43213";
const MATH: &str = "H5P.MathDisplay-1.0";
const FORMULA: &str = r#"{"text":"<p>\\(x\\)</p>"}"#;

fn data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

/// An assets folder and an empty user library folder, as after a fresh installation.
struct Install {
    tmp: tempfile::TempDir,
}

impl Install {
    fn new() -> Self {
        let install = Self {
            tmp: tempfile::tempdir().unwrap(),
        };
        for part in ["core", "editor"] {
            copy_dir_recursive(&data().join(part), &install.assets().join(part)).unwrap();
        }
        fs::create_dir(install.user()).unwrap();
        install
    }

    fn assets(&self) -> PathBuf {
        self.tmp.path().join("assets")
    }

    fn user(&self) -> PathBuf {
        self.tmp.path().join("user")
    }

    /// Content types as a user gets them from the Hub: none of them brings H5P.MathDisplay along.
    fn with_content_types(self, layer: &Path) -> Self {
        for folder in ["Test.Main-1.0", "H5P.DragQuestion-1.15"] {
            let src = data().join("mathjax-libs/editor-addon").join(folder);
            copy_dir_recursive(&src, &layer.join(folder)).unwrap();
        }
        self
    }

    /// Puts the synthetic H5P.MathDisplay with this patch version into a layer.
    fn with_math(self, layer: &Path, patch: u32) -> Self {
        write_math(&layer.join(MATH), patch);
        self
    }

    fn workspace(&self) -> Arc<WorkspaceManager> {
        // `discover` prefers this variable to the folder it is given.
        std::env::remove_var("H5P_STUDIO_ASSETS_DIR");
        let paths = H5pAssetPaths::discover(&[self.assets()], Some(self.user())).unwrap();
        assert_eq!(
            paths.core_dir,
            self.assets().join("core").canonicalize().unwrap()
        );
        let manifest = CoreAssetManifest::embedded_v128().unwrap();
        Arc::new(WorkspaceManager::new(paths, manifest).unwrap())
    }

    fn package(&self, embedded_math_patch: Option<u32>) -> PathBuf {
        let path = self.tmp.path().join("content.h5p");
        let h5p = json!({
            "title": "Math", "language": "en", "mainLibrary": "Test.Main", "embedTypes": ["iframe"],
            "preloadedDependencies": [{"machineName":"Test.Main","majorVersion":1,"minorVersion":0}]
        });
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let opts = SimpleFileOptions::default();
        zip.start_file("h5p.json", opts).unwrap();
        zip.write_all(h5p.to_string().as_bytes()).unwrap();
        zip.start_file("content/content.json", opts).unwrap();
        zip.write_all(FORMULA.as_bytes()).unwrap();
        if let Some(patch) = embedded_math_patch {
            let dir = self.tmp.path().join("embedded");
            write_math(&dir, patch);
            for file in [
                "library.json",
                "dist/h5p-math-display.js",
                "dist/mathjax.js",
            ] {
                zip.start_file(format!("{MATH}/{file}"), opts).unwrap();
                zip.write_all(&fs::read(dir.join(file)).unwrap()).unwrap();
            }
        }
        zip.finish().unwrap();
        path
    }
}

fn write_math(dir: &Path, patch: u32) {
    copy_dir_recursive(&data().join("mathjax-libs/dist-addon").join(MATH), dir).unwrap();
    let file = dir.join("library.json");
    let mut meta: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    meta["patchVersion"] = json!(patch);
    fs::write(file, meta.to_string()).unwrap();
}

async fn get(ws: &Arc<WorkspaceManager>, uri: &str) -> (StatusCode, String) {
    let app = h5p_core::server::build_router(ws.clone(), SECRET, HOST);
    let req = Request::builder()
        .uri(format!("/{SECRET}{uri}"))
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    let status = res.status();
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

/// Whether the player of a content with a formula, and the editor of Drag and Drop, load
/// H5P.MathDisplay.
async fn loads_math(ws: &Arc<WorkspaceManager>, package: &Path, set: LibrarySet) -> (bool, bool) {
    let doc = ws.open_h5p(package, set).unwrap();
    let script = format!("{MATH}/dist/h5p-math-display.js");
    let (status, player) = get(ws, &format!("/view/player/{}", doc.session_id)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, editor) = get(
        ws,
        &format!(
            "/h5p/ajax/{}?action=libraries&machineName=H5P.DragQuestion&majorVersion=1&minorVersion=15",
            doc.session_id
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{editor}");
    (player.contains(&script), editor.contains(&script))
}

fn math_patch(ws: &WorkspaceManager, package: &Path) -> u32 {
    let doc = ws.open_h5p(package, LibrarySet::V128).unwrap();
    let session = ws.get_session(&doc.session_id).unwrap();
    let view = session.read().library_view.clone();
    view.values()
        .find(|lib| lib.id.machine_name == "H5P.MathDisplay")
        .expect("H5P.MathDisplay")
        .meta
        .patch_version
}

#[tokio::test]
async fn without_the_library_neither_player_nor_editor_typeset_formulas() {
    let install = Install::new();
    let user = install.user();
    let install = install.with_content_types(&user);
    let ws = install.workspace();
    let package = install.package(None);
    assert_eq!(
        loads_math(&ws, &package, LibrarySet::V128).await,
        (false, false)
    );
}

#[tokio::test]
async fn bundled_math_display_reaches_player_and_editor() {
    let install = Install::new();
    let (user, bundled) = (install.user(), install.assets().join("bundled-libraries"));
    let install = install.with_content_types(&user).with_math(&bundled, 50);
    let ws = install.workspace();
    let package = install.package(None);
    for set in [LibrarySet::V128, LibrarySet::Classic] {
        assert_eq!(
            loads_math(&ws, &package, set).await,
            (true, true),
            "{set:?}"
        );
    }

    let listed = ws.list_installed_libraries();
    let math = listed.iter().find(|lib| lib.folder_name == MATH).unwrap();
    assert!(!math.is_user_installed);
    assert!(ws.delete_user_library(MATH).is_err());
    assert!(bundled.join(MATH).join("library.json").is_file());
}

/// A development checkout has `libraries` and `libraries-v128` next to the bundled libraries.
#[test]
fn the_newer_patch_of_installed_and_bundled_library_is_used() {
    for layer in ["libraries", "libraries-v128", "../user"] {
        for (installed, used) in [(5, 50), (49, 50), (51, 51)] {
            let install = Install::new();
            let (assets, user) = (install.assets(), install.user());
            fs::create_dir_all(assets.join("libraries")).unwrap();
            fs::create_dir_all(assets.join("libraries-v128")).unwrap();
            let install = install
                .with_content_types(&user)
                .with_math(&assets.join("bundled-libraries"), 50)
                .with_math(&assets.join(layer), installed);
            let package = install.package(None);
            let ws = install.workspace();
            assert_eq!(math_patch(&ws, &package), used, "{layer} {installed}");
        }
    }
}

#[test]
fn an_older_copy_of_the_user_stays_on_the_disk_unchanged() {
    let install = Install::new();
    let (user, bundled) = (install.user(), install.assets().join("bundled-libraries"));
    let install = install
        .with_content_types(&user)
        .with_math(&bundled, 50)
        .with_math(&user, 5);
    let file = user.join(MATH).join("library.json");
    let before = fs::read(&file).unwrap();
    let ws = install.workspace();
    for set in [LibrarySet::V128, LibrarySet::Classic] {
        let view = ws.libraries().prepared_view(set);
        let math = view.values().find(|l| l.dir.ends_with(MATH)).unwrap();
        assert_eq!(math.meta.patch_version, 50, "{set:?}");
    }
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn of_two_equal_patches_the_users_copy_is_used() {
    let install = Install::new();
    let (user, bundled) = (install.user(), install.assets().join("bundled-libraries"));
    let install = install.with_math(&bundled, 50).with_math(&user, 50);
    let listed = install.workspace().list_installed_libraries();
    assert!(listed
        .iter()
        .any(|l| l.folder_name == MATH && l.is_user_installed));
}

#[test]
fn removing_the_users_newer_copy_brings_the_bundled_one_back() {
    let install = Install::new();
    let (user, bundled) = (install.user(), install.assets().join("bundled-libraries"));
    let install = install
        .with_content_types(&user)
        .with_math(&bundled, 50)
        .with_math(&user, 51);
    let ws = install.workspace();
    let package = install.package(None);
    assert_eq!(math_patch(&ws, &package), 51);
    ws.delete_user_library(MATH).unwrap();
    assert_eq!(math_patch(&ws, &package), 50);
}

#[test]
fn the_newer_patch_of_document_and_bundle_is_used() {
    let install = Install::new();
    let (user, bundled) = (install.user(), install.assets().join("bundled-libraries"));
    let install = install.with_content_types(&user).with_math(&bundled, 50);
    let ws = install.workspace();
    assert_eq!(math_patch(&ws, &install.package(Some(5))), 50);
    assert_eq!(math_patch(&ws, &install.package(Some(51))), 51);
}

fn payload() -> SavePayload {
    SavePayload {
        main_library: "Test.Main 1.0".into(),
        params: serde_json::from_str(FORMULA).unwrap(),
        metadata: json!({ "title": "Math" }),
    }
}

/// The library built by `scripts/fetch-mathdisplay.sh`, in a store that is clean otherwise.
#[tokio::test]
#[ignore = "needs the real library; run scripts/fetch-mathdisplay.sh first"]
async fn real_math_display_works_from_a_clean_store_and_in_saved_packages() {
    let real = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/h5p/bundled-libraries")
        .join(MATH);
    let install = Install::new();
    let (user, bundled) = (install.user(), install.assets().join("bundled-libraries"));
    let install = install.with_content_types(&user);
    copy_dir_recursive(&real, &bundled.join(MATH)).unwrap();
    let ws = install.workspace();
    let package = install.package(None);
    assert_eq!(math_patch(&ws, &package), 50);
    assert_eq!(
        loads_math(&ws, &package, LibrarySet::V128).await,
        (true, true)
    );

    // Its parts come from the local server. 1.0.50 brings its own MathJax: no settings for it.
    let doc = ws.open_h5p(&package, LibrarySet::V128).unwrap();
    let (_, player) = get(&ws, &format!("/view/player/{}", doc.session_id)).await;
    assert!(!player.contains("libraryConfig"));
    for file in [
        "h5p-math-display.css",
        "dist/mathjax.js",
        "dist/input/tex/extensions/mhchem.js",
        "dist/mathjax-newcm-font/chtml/woff2/mjx-ncm-n.woff2",
        "dist/mathjax-mhchem-font-extension/chtml.js",
        "dist/sre/speech-worker.js",
        "dist/sre/mathmaps/base.json",
    ] {
        let uri = format!("/h5p/libraries/{}/{MATH}/{file}", doc.session_id);
        assert_eq!(get(&ws, &uri).await.0, StatusCode::OK, "{file}");
    }

    // Moodle, Drupal and WordPress refuse a package with any other file in a library (the list of
    // H5P core 1.28: `$defaultContentWhitelist` and `$defaultLibraryWhitelistExtras`).
    let allowed = "json png jpg jpeg gif bmp tif tiff eot ttf woff woff2 otf webm mp4 ogg mp3 m4a \
                   wav txt pdf rtf doc docx xls xlsx ppt pptx odt ods odp csv diff patch swf md \
                   textile vtt webvtt gltf glb js css svg xml";
    let saved = install.tmp.path().join("saved.h5p");
    ws.save_session(&doc.session_id, payload(), Some(saved.clone()))
        .await
        .unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&saved).unwrap()).unwrap();
    let names: Vec<String> = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().to_string())
        .filter(|name| name.starts_with(MATH))
        .collect();
    assert!(names.contains(&format!("{MATH}/LICENSE.txt")), "{names:?}");
    for name in &names {
        let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
        assert!(allowed.split_whitespace().any(|e| e == extension), "{name}");
    }

    // The saved package carries the library to an app without it.
    let other = Install::new();
    let ws = other.workspace();
    assert_eq!(math_patch(&ws, &saved), 50);
}
