//! The command line tool on packages that can't be exported.
use serde_json::json;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output};
use zip::write::SimpleFileOptions;

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Assets with empty core files and the library `Test.Main 1.0`.
fn assets(root: &Path) {
    let manifest = h5p_core::CoreAssetManifest::embedded_v128().unwrap();
    for file in manifest
        .player_core_scripts
        .iter()
        .chain(&manifest.core_styles)
    {
        write(&root.join("core").join(file), "");
    }
    write(&root.join("core/js/h5p.js"), "");
    write(&root.join("editor/scripts/h5peditor.js"), "");
    let library = json!({
        "title": "Main", "machineName": "Test.Main", "majorVersion": 1, "minorVersion": 0,
        "patchVersion": 0, "runnable": 1
    });
    write(
        &root.join("libraries/Test.Main-1.0/library.json"),
        &library.to_string(),
    );
}

fn package(path: &Path, content: Option<&str>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let h5p = json!({
        "title": "T", "language": "en", "mainLibrary": "Test.Main", "embedTypes": ["iframe"],
        "preloadedDependencies": [{ "machineName": "Test.Main", "majorVersion": 1, "minorVersion": 0 }]
    });
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    let options = SimpleFileOptions::default();
    zip.start_file("h5p.json", options).unwrap();
    zip.write_all(h5p.to_string().as_bytes()).unwrap();
    zip.start_file("content/images/a.png", options).unwrap();
    zip.write_all(b"PNG").unwrap();
    if let Some(content) = content {
        zip.start_file("content/content.json", options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn export(root: &Path, input: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_h5p-export"))
        .env("H5P_STUDIO_ASSETS_DIR", root.join("assets"))
        .arg("-i")
        .arg(input)
        .arg("-o")
        .arg(root.join("out"))
        .output()
        .unwrap()
}

#[test]
fn package_without_content_json_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    assets(&root.join("assets"));
    let input = root.join("empty.h5p");
    package(&input, None);
    let result = export(root, &input);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("FAILED empty: "), "{stderr}");
    assert!(stderr.contains("Missing content/content.json"), "{stderr}");
    assert!(!root.join("out").exists());
}

#[test]
fn batch_exports_the_others_and_reports_the_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    assets(&root.join("assets"));
    package(&root.join("in/a.h5p"), None);
    package(&root.join("in/b.h5p"), Some("{}"));
    let result = export(root, &root.join("in"));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("FAILED a: "), "{stderr}");
    assert!(!stderr.contains("FAILED b"), "{stderr}");
    assert!(!root.join("out/a").exists());
    assert!(root.join("out/b/HTML/index.html").is_file());
    assert!(root.join("out/b/SCORM/b.zip").is_file());
}
