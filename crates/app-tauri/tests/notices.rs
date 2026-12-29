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
