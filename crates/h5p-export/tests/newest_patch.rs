//! Which patch version of a library an export contains when the package and the installation have
//! the same major.minor version.
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use h5p_export::{
    export_session_html, export_session_html_zip, export_session_scorm12, ExportOptions,
};
use serde_json::json;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

const LIBRARIES: [&str; 2] = ["Test.Main", "Test.Part"];

fn library_json(name: &str, patch: u32) -> String {
    let parts = match name {
        "Test.Main" => {
            json!([{ "machineName": "Test.Part", "majorVersion": 1, "minorVersion": 5 }])
        }
        _ => json!([]),
    };
    json!({
        "title": name, "machineName": name, "majorVersion": 1, "minorVersion": 5,
        "patchVersion": patch, "runnable": 1, "preloadedJs": [{ "path": "a.js" }],
        "preloadedDependencies": parts
    })
    .to_string()
}

fn script(name: &str, origin: &str) -> String {
    format!("/* {name} {origin} */")
}

fn workspace(tmp: &Path, installed_patch: u32) -> WorkspaceManager {
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../h5p-core/tests/data");
    let mut manifest = CoreAssetManifest::embedded_v128().unwrap();
    manifest.player_core_scripts = vec!["one.js".into()];
    manifest.core_styles = vec!["one.css".into()];
    let core_dir = tmp.join("core");
    fs::create_dir_all(&core_dir).unwrap();
    fs::write(core_dir.join("one.js"), "").unwrap();
    fs::write(core_dir.join("one.css"), "").unwrap();
    let user = tmp.join("user");
    for name in LIBRARIES {
        let dir = user.join(format!("{name}-1.5"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("library.json"),
            library_json(name, installed_patch),
        )
        .unwrap();
        fs::write(dir.join("a.js"), script(name, "installed")).unwrap();
    }
    let paths = H5pAssetPaths {
        core_dir,
        editor_dir: data.join("editor"),
        classic_libraries_dir: data.join("libraries"),
        v128_libraries_dir: None,
        user_libraries_dir: Some(user),
        mathjax_dir: None,
    };
    WorkspaceManager::new(paths, manifest).unwrap()
}

fn package(path: &Path, patch: u32) {
    let mut files = vec![
        (
            "h5p.json".to_string(),
            json!({
                "title": "Patch", "language": "en", "mainLibrary": "Test.Main",
                "embedTypes": ["iframe"],
                "preloadedDependencies": [
                    { "machineName": "Test.Main", "majorVersion": 1, "minorVersion": 5 }
                ]
            })
            .to_string(),
        ),
        ("content/content.json".to_string(), "{}".to_string()),
    ];
    for name in LIBRARIES {
        let dir = format!("{name}-1.5");
        files.push((format!("{dir}/library.json"), library_json(name, patch)));
        files.push((format!("{dir}/a.js"), script(name, "packaged")));
    }
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    for (name, body) in files {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn page_in_zip(path: &Path) -> String {
    let mut zip = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut page = String::new();
    zip.by_name("index.html")
        .unwrap()
        .read_to_string(&mut page)
        .unwrap();
    page
}

/// Exports in all three formats and checks that every library is there once, from `origin`.
fn assert_exported(installed: u32, packaged: u32, origin: &str, other: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), installed);
    let file = tmp.path().join("in.h5p");
    package(&file, packaged);
    let id = ws.open_h5p(&file, LibrarySet::V128).unwrap().session_id;
    let options = ExportOptions::default();
    let (html, html_zip, scorm) = (
        tmp.path().join("html"),
        tmp.path().join("html.zip"),
        tmp.path().join("scorm.zip"),
    );
    export_session_html(&ws, &id, &html, &options).unwrap();
    export_session_html_zip(&ws, &id, &html_zip, &options).unwrap();
    export_session_scorm12(&ws, &id, &scorm, &options).unwrap();
    let newest = installed.max(packaged);
    for (format, page) in [
        ("html", fs::read_to_string(html.join("index.html")).unwrap()),
        ("html zip", page_in_zip(&html_zip)),
        ("scorm", page_in_zip(&scorm)),
    ] {
        for name in LIBRARIES {
            assert!(page.contains(&script(name, origin)), "{format}: {name}");
            assert!(!page.contains(&script(name, other)), "{format}: {name}");
            let notice = format!("From: {name} 1.5.{newest}\n");
            assert!(page.contains(&notice), "{format}: {name}");
        }
    }
}

#[test]
fn newer_libraries_of_the_package_are_exported() {
    assert_exported(15, 53, "packaged", "installed");
}

#[test]
fn newer_installed_libraries_are_exported() {
    assert_exported(53, 15, "installed", "packaged");
}

#[test]
fn installed_libraries_are_exported_when_the_patch_is_equal() {
    assert_exported(53, 53, "installed", "packaged");
}
