//! Exports of new content with a formula, made right after installing the app: the only copy of
//! H5P.MathDisplay is the one the app ships (issue #12).
use h5p_core::package::copy_dir_recursive;
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use h5p_export::scorm::export_scorm12;
use h5p_export::{export_session_html, export_session_html_zip, ExportOptions};
use serde_json::json;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Something only the script of H5P.MathDisplay contains.
const MARKER: &str = "the formula library";

fn fresh_installation(tmp: &Path) -> WorkspaceManager {
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../h5p-core/tests/data");
    let assets = tmp.join("assets");
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    for file in manifest
        .player_core_scripts
        .iter()
        .chain(&manifest.core_styles)
    {
        let path = assets.join("core").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "/* core */").unwrap();
    }
    copy_dir_recursive(&data.join("editor"), &assets.join("editor")).unwrap();
    let math = assets.join("bundled-libraries/H5P.MathDisplay-1.0");
    copy_dir_recursive(
        &data.join("mathjax-libs/dist-addon/H5P.MathDisplay-1.0"),
        &math,
    )
    .unwrap();
    fs::write(
        math.join("dist/h5p-math-display.js"),
        format!("/* {MARKER} */"),
    )
    .unwrap();
    let text = tmp.join("user/Test.Text-1.0");
    fs::create_dir_all(&text).unwrap();
    let library = json!({
        "title": "Text", "machineName": "Test.Text", "majorVersion": 1, "minorVersion": 0,
        "patchVersion": 0, "runnable": 1, "preloadedJs": [{ "path": "main.js" }]
    });
    fs::write(text.join("library.json"), library.to_string()).unwrap();
    fs::write(text.join("main.js"), "/* main */").unwrap();
    // `discover` prefers this variable to the folder it is given.
    std::env::remove_var("H5P_STUDIO_ASSETS_DIR");
    let paths = H5pAssetPaths::discover(&[assets], Some(tmp.join("user"))).unwrap();
    WorkspaceManager::new(paths, manifest).unwrap()
}

fn page_in(zip: &Path) -> String {
    let mut zip = zip::ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
    let mut page = String::new();
    zip.by_name("index.html")
        .unwrap()
        .read_to_string(&mut page)
        .unwrap();
    page
}

#[test]
fn every_export_of_new_content_brings_the_formula_library() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = fresh_installation(tmp.path());
    let options = ExportOptions::default();
    for (text, expected) in [(r"<p>\(\pi\)</p>", true), ("<p>no formula</p>", false)] {
        let id = ws.create_new(LibrarySet::V128).unwrap().session_id;
        let payload = SavePayload {
            main_library: "Test.Text 1.0".into(),
            params: json!({ "text": text }),
            metadata: json!({ "title": "New" }),
        };
        ws.apply_editor_state(&id, payload).unwrap();

        let folder = tmp.path().join(format!("folder-{expected}"));
        export_session_html(&ws, &id, &folder, &options).unwrap();
        let html_zip = tmp.path().join(format!("html-{expected}.zip"));
        export_session_html_zip(&ws, &id, &html_zip, &options).unwrap();
        let scorm_zip = tmp.path().join(format!("scorm-{expected}.zip"));
        {
            let session = ws.get_session(&id).unwrap();
            let s = session.read();
            export_scorm12(
                &ws.assets,
                &ws.manifest,
                &s.h5p_json,
                &s.content_json,
                &s.content_dir(),
                &s.library_view,
                &scorm_zip,
                &options,
            )
            .unwrap();
        }
        for (kind, page) in [
            (
                "folder",
                fs::read_to_string(folder.join("index.html")).unwrap(),
            ),
            ("zip", page_in(&html_zip)),
            ("scorm", page_in(&scorm_zip)),
        ] {
            assert_eq!(page.contains(MARKER), expected, "{kind}: {text}");
        }
    }
}
