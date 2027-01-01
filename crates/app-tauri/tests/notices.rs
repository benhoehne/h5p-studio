//! The app packages take the third-party notices along (`scripts/check-notices.sh` checks the built
//! packages).
use serde_json::Value;
use std::fs;
use std::path::Path;

#[test]
fn notices_are_a_resource_of_the_app() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let config: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("tauri.conf.json")).unwrap()).unwrap();
    let resources = config["bundle"]["resources"].as_object().unwrap();
    let (source, _) = resources
        .iter()
        .find(|(_, target)| *target == "THIRD_PARTY_NOTICES.md")
        .expect("THIRD_PARTY_NOTICES.md is not in bundle.resources");
    let text = fs::read_to_string(dir.join(source)).unwrap();
    for part in [
        "Philip Hutchison",
        "lmihaidaniel",
        "Permission is hereby granted",
        "H5P core",
        "MathJax",
    ] {
        assert!(text.contains(part), "{part}");
    }
    // The folders with the license texts of H5P core and MathJax go along as a whole.
    for folder in ["assets/h5p/core/", "assets/h5p/mathjax/"] {
        assert!(
            resources.values().any(|target| target == folder),
            "{folder}"
        );
    }
}

/// Tauri's build fails if a resource folder is missing, and an app without the files would be
/// incomplete: everything that lists these folders has to name all of them.
#[test]
fn every_list_names_all_asset_folders() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();
    let config: Value = serde_json::from_str(&read("crates/app-tauri/tauri.conf.json")).unwrap();
    let folders: Vec<&str> = config["bundle"]["resources"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, target)| target.as_str().unwrap().ends_with('/'))
        .map(|(source, target)| {
            assert_eq!(source.strip_prefix("../../"), target.as_str());
            target.as_str().unwrap().trim_end_matches('/')
        })
        .collect();
    assert!(folders.contains(&"assets/h5p/bundled-libraries"));

    let ci = read(".github/workflows/ci.yml");
    let mkdir = ci.lines().find(|l| l.contains("mkdir -p")).unwrap();
    for folder in &folders {
        assert!(mkdir.split_whitespace().any(|w| w == *folder), "{folder}");
        let ignored = read(".gitignore");
        assert!(ignored.lines().any(|l| l == *folder), "{folder}");
    }

    let script = read("scripts/fetch-mathdisplay.sh");
    assert!(script.contains("assets/h5p/bundled-libraries/H5P.MathDisplay-1.0\""));
    for list in [".github/workflows/release.yml", "scripts/package-macos.sh"] {
        let text = read(list);
        for part in [
            "fetch-h5p-core.sh",
            "fetch-mathjax.sh",
            "fetch-mathdisplay.sh",
            "bundled-libraries/H5P.MathDisplay-1.0/library.json",
        ] {
            assert!(text.contains(part), "{list}: {part}");
        }
    }
    assert!(read("scripts/check-notices.sh")
        .contains("assets/h5p/bundled-libraries/H5P.MathDisplay-1.0/LICENSE.txt"));
}
