//! The order in which library CSS and JS is loaded decides which rule wins between equally
//! specific selectors, so it must follow the package and be the same on every run.
use h5p_core::package::resolve_package_libraries;
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibraryId, LibrarySet, WorkspaceManager};
use h5p_export::{export_session_html, ExportOptions};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use zip::write::SimpleFileOptions;

/// Dependency order written in h5p.json: neither alphabetical nor its reverse.
const LISTED: [&str; 6] = [
    "Test.Mike",
    "Test.Alpha",
    "Test.Zulu",
    "Test.Echo",
    "Test.Root",
    "Test.Bravo",
];

fn workspace(tmp: &Path) -> Arc<WorkspaceManager> {
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    let core_dir = tmp.join("core");
    for rel in manifest
        .player_core_scripts
        .iter()
        .chain(&manifest.core_styles)
    {
        let p = core_dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "/* stub */").unwrap();
    }
    let user = tmp.join("user");
    for name in LISTED.iter().chain(&["Test.InContentB", "Test.InContentA"]) {
        let dir = user.join(format!("{name}-1.0"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.css"), format!("/* css {name} */")).unwrap();
        fs::write(dir.join("a.js"), format!("/* js {name} */")).unwrap();
        let meta = json!({
            "title": name, "machineName": name, "majorVersion": 1, "minorVersion": 0,
            "patchVersion": 0, "runnable": 1,
            "preloadedCss": [{ "path": "a.css" }], "preloadedJs": [{ "path": "a.js" }]
        });
        fs::write(dir.join("library.json"), meta.to_string()).unwrap();
    }
    fs::create_dir_all(tmp.join("editor")).unwrap();
    fs::create_dir_all(tmp.join("libraries")).unwrap();
    let paths = H5pAssetPaths {
        core_dir,
        editor_dir: tmp.join("editor"),
        classic_libraries_dir: tmp.join("libraries"),
        v128_libraries_dir: None,
        user_libraries_dir: Some(user),
        mathjax_dir: None,
    };
    Arc::new(WorkspaceManager::new(paths, manifest).unwrap())
}

fn content() -> Value {
    json!({ "items": [
        { "library": "Test.InContentB 1.0", "params": {} },
        { "library": "Test.InContentA 1.0", "params": {} }
    ] })
}

fn write_package(path: &Path) {
    let deps: Vec<Value> = LISTED
        .iter()
        .map(|n| json!({ "machineName": n, "majorVersion": 1, "minorVersion": 0 }))
        .collect();
    let h5p = json!({
        "title": "Order", "language": "en", "mainLibrary": "Test.Root",
        "embedTypes": ["iframe"], "preloadedDependencies": deps
    });
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let opts = SimpleFileOptions::default();
    zip.start_file("h5p.json", opts).unwrap();
    zip.write_all(h5p.to_string().as_bytes()).unwrap();
    zip.start_file("content/content.json", opts).unwrap();
    zip.write_all(content().to_string().as_bytes()).unwrap();
    zip.finish().unwrap();
}

/// Library names in the order in which `marker` (e.g. `/* css `) introduces them.
fn names(html: &str, marker: &str) -> Vec<String> {
    html.match_indices(marker)
        .map(|(i, m)| {
            html[i + m.len()..]
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[test]
fn export_loads_libraries_in_package_order_on_every_run() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let pkg = tmp.path().join("order.h5p");
    write_package(&pkg);
    let mut expected: Vec<&str> = LISTED.to_vec();
    expected.extend(["Test.InContentA", "Test.InContentB"]);

    for run in 0..10 {
        let doc = ws.open_h5p(&pkg, LibrarySet::V128).unwrap();
        let out = tmp.path().join(format!("out{run}"));
        export_session_html(&ws, &doc.session_id, &out, &ExportOptions::default()).unwrap();
        let html = fs::read_to_string(out.join("index.html")).unwrap();
        assert_eq!(names(&html, "/* css "), expected, "CSS, run {run}");
        assert_eq!(names(&html, "/* js "), expected, "JS, run {run}");
    }
}

#[test]
fn saved_dependency_list_is_the_same_on_every_run() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path());
    let view = ws.libraries().prepared_view(LibrarySet::V128);
    let items: Vec<Value> = LISTED
        .iter()
        .map(|n| json!({ "library": format!("{n} 1.0"), "params": {} }))
        .collect();
    let main = LibraryId::new("Test.InContentA", 1, 0);
    for run in 0..10 {
        let (deps, _, _) = resolve_package_libraries(&main, &json!({ "items": items }), &view);
        let got: Vec<&str> = deps.iter().map(|d| d.machine_name.as_str()).collect();
        let want = [
            "Test.Alpha",
            "Test.Bravo",
            "Test.Echo",
            "Test.Mike",
            "Test.Root",
            "Test.Zulu",
            "Test.InContentA",
        ];
        assert_eq!(got, want, "run {run}");
    }
}
