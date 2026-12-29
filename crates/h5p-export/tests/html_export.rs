use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use h5p_export::brand::{brand_css, brand_variables, contrast_ratio, parse_hex_color};
use h5p_export::css::process_stylesheet;
use h5p_export::{export_session_html, export_session_html_zip, ExportOptions};
use serde_json::json;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use zip::ZipArchive;

fn synthetic_workspace() -> (tempfile::TempDir, WorkspaceManager) {
    let tmp = tempfile::tempdir().unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../h5p-core/tests/data");
    let manifest = CoreAssetManifest::embedded_v128().unwrap();

    let core_dir = tmp.path().join("core");
    for rel in &manifest.player_core_scripts {
        let p = core_dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, format!("/* stub {rel} */")).unwrap();
    }
    for rel in &manifest.core_styles {
        let p = core_dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        let body = if rel.ends_with("h5p-theme.css") {
            ".h5p-theme { & .nested { color: red; } }\n.h5p-theme-button { border-radius: 4px; }"
        } else {
            "/* stub css */"
        };
        fs::write(&p, body).unwrap();
    }

    let paths = H5pAssetPaths {
        core_dir,
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: None,
        mathjax_dir: None,
    };
    let ws = WorkspaceManager::new(paths, manifest).unwrap();
    (tmp, ws)
}

#[test]
fn css_bundler_preserves_css_nesting_and_inlines_relative_urls() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("styles")).unwrap();
    fs::create_dir_all(root.join("fonts")).unwrap();
    fs::write(root.join("fonts/test.woff2"), b"WOFF2BYTES").unwrap();

    let nested_css = r#"
@font-face {
  font-family: 'TestFont';
  src: url('../fonts/test.woff2?v=1.28') format('woff2');
}
.h5p-components {
  & .nested-child {
    color: var(--h5p-theme-main-cta-base);
  }
}
.h5p-theme-button {
  border-radius: 6px;
}
"#;
    let mut used = HashSet::new();
    let out = process_stylesheet(root, "styles/main.css", nested_css, &mut used);

    assert!(out.contains("data:font/woff2;base64,"));
    assert!(out.contains("& .nested-child"));
    assert!(out.contains(".h5p-theme-button"));
    assert!(out.contains("border-radius: 6px;"));
    assert!(used.contains("fonts/test.woff2"));
}

#[test]
fn brand_css_enforces_wcag_contrast_and_rejects_invalid_inputs() {
    let white = [255.0, 255.0, 255.0];
    for hex in ["#0d7f86", "#ff0000", "#ffff00", "#112233", "#abc"] {
        let vars = brand_variables(hex).unwrap();
        let map: std::collections::HashMap<_, _> = vars.into_iter().collect();
        let base = parse_hex_color(map["main-cta-base"].as_str()).unwrap();
        let on_base = parse_hex_color(map["contrast-cta"].as_str()).unwrap();
        let on_white = parse_hex_color(map["contrast-cta-white"].as_str()).unwrap();
        assert!(
            contrast_ratio(base, on_base) >= 4.5,
            "contrast on base for {hex} must be >= 4.5"
        );
        assert!(
            contrast_ratio(on_white, white) >= 4.5,
            "contrast on white for {hex} must be >= 4.5"
        );
    }

    assert!(brand_css(Some("not-a-color"), None).is_err());
    assert!(brand_css(None, Some("Arial; }</style><script>")).is_err());

    let css = brand_css(Some("#0d7f86"), Some("inherit"))
        .unwrap()
        .unwrap();
    assert!(css.contains("--h5p-theme-main-cta-base: #0d7f86;"));
    assert!(css.contains("--h5p-theme-font-name: inherit;"));
}

#[test]
fn export_session_html_produces_standalone_index_and_prefixed_media() {
    let (_guard, ws) = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();

    // Put a synthetic media file inside the session's content/images/
    let content_dir = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir();
    fs::create_dir_all(content_dir.join("images")).unwrap();
    fs::write(content_dir.join("images/photo.png"), b"PNGDATA").unwrap();

    ws.apply_editor_state(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({
                "text": "Hello Standalone HTML",
                "image": { "path": "images/photo.png" }
            }),
            metadata: json!({ "title": "Export Test", "defaultLanguage": "de" }),
        },
    )
    .unwrap();

    let out_dir = tempfile::tempdir().unwrap();
    let opts = ExportOptions {
        language: "de".into(),
        brand_color: Some("#0d7f86".into()),
        brand_font: Some("inherit".into()),
        ..ExportOptions::default()
    };
    let summary = export_session_html(&ws, &doc.session_id, out_dir.path(), &opts).unwrap();
    assert_eq!(summary.media_files_count, 1);
    assert!(out_dir.path().join("index.html").is_file());
    assert!(out_dir.path().join("index/images/photo.png").is_file());

    let html = fs::read_to_string(out_dir.path().join("index.html")).unwrap();
    assert!(html.contains("H5PIntegration ="));
    assert!(html.contains("index/images/photo.png"));
    assert!(html.contains("--h5p-theme-main-cta-base: #0d7f86;"));
    assert!(html.contains("Test.Main 1.1"));
    assert!(html.contains(".h5p-theme-button { border-radius: 4px; }"));
}

#[test]
fn export_applies_the_library_hotfixes_the_player_gets() {
    let tmp = tempfile::tempdir().unwrap();
    let (_guard, ws) = {
        // A user library dir with a Drag and Drop player whose span rule needs the
        // MathJax hotfix (see h5p_core::compat).
        let lib = tmp.path().join("H5P.DragQuestion-1.15");
        fs::create_dir_all(lib.join("css")).unwrap();
        fs::write(
            lib.join("library.json"),
            r#"{"title":"Drag and Drop","machineName":"H5P.DragQuestion","majorVersion":1,
                "minorVersion":15,"patchVersion":37,"runnable":1,"embedTypes":["iframe"],
                "preloadedJs":[{"path":"dq.js"}],"preloadedCss":[{"path":"css/dragquestion.css"}]}"#,
        )
        .unwrap();
        fs::write(lib.join("semantics.json"), "[]").unwrap();
        fs::write(lib.join("dq.js"), "/* dq */").unwrap();
        fs::write(
            lib.join("css/dragquestion.css"),
            ".h5p-dragquestion .h5p-draggable p:not(.h5p-hidden-read),\n\
             .h5p-dragquestion .h5p-draggable span:not(.h5p-hidden-read) {\n  width: 100%;\n}\n",
        )
        .unwrap();
        let (guard, ws) = synthetic_workspace();
        let mut paths = ws.assets.clone();
        paths.user_libraries_dir = Some(tmp.path().to_path_buf());
        let ws = WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap();
        (guard, ws)
    };
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    ws.apply_editor_state(
        &doc.session_id,
        SavePayload {
            main_library: "H5P.DragQuestion 1.15".into(),
            params: json!({}),
            metadata: json!({ "title": "Hotfix Test" }),
        },
    )
    .unwrap();

    let out_dir = tempfile::tempdir().unwrap();
    export_session_html(
        &ws,
        &doc.session_id,
        out_dir.path(),
        &ExportOptions::default(),
    )
    .unwrap();
    let html = fs::read_to_string(out_dir.path().join("index.html")).unwrap();
    assert!(
        html.contains(".h5p-dragquestion .h5p-draggable span:not(.h5p-hidden-read):not(:where(.MathJax_Preview,"),
        "the exported stylesheet carries the MathJax hotfix"
    );
    assert!(!html.contains(".h5p-dragquestion .h5p-draggable span:not(.h5p-hidden-read) {"));
}

#[test]
fn export_copies_only_content_files_with_plain_relative_paths() {
    let (_guard, ws) = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let content_dir = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir();
    let secret: &[u8] = b"not for export";
    // A path the old `..` check accepted: on Windows the absolute path of a file outside the
    // content folder (Path::join resolves to it), elsewhere a file under a `C:` folder.
    let outside = tempfile::tempdir().unwrap();
    let sneaky = if cfg!(windows) {
        let file = outside.path().join("secret.txt");
        fs::write(&file, secret).unwrap();
        file.to_string_lossy().replace('\\', "/")
    } else {
        fs::create_dir_all(content_dir.join("C:")).unwrap();
        fs::write(content_dir.join("C:/secret.txt"), secret).unwrap();
        "C:/secret.txt".to_string()
    };
    fs::create_dir_all(content_dir.join("images")).unwrap();
    fs::write(content_dir.join("images/photo.png"), b"PNGDATA").unwrap();
    ws.apply_editor_state(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({
                "text": "Paths",
                "image": { "path": "images/photo.png" },
                "attachment": { "path": sneaky }
            }),
            metadata: json!({ "title": "Paths" }),
        },
    )
    .unwrap();

    let out_dir = tempfile::tempdir().unwrap();
    let summary = export_session_html(
        &ws,
        &doc.session_id,
        out_dir.path(),
        &ExportOptions::default(),
    )
    .unwrap();
    assert_eq!(summary.media_files_count, 1, "only images/photo.png");
    let mut stack = vec![out_dir.path().to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                assert_ne!(fs::read(&p).unwrap(), secret, "{}", p.display());
            }
        }
    }
}

#[test]
fn export_session_html_zip_matches_folder_layout() {
    let (_guard, ws) = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();

    let content_dir = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir();
    fs::create_dir_all(content_dir.join("images")).unwrap();
    fs::write(content_dir.join("images/photo.png"), b"PNGDATA").unwrap();

    ws.apply_editor_state(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({
                "text": "Hello Standalone HTML ZIP",
                "image": { "path": "images/photo.png" }
            }),
            metadata: json!({ "title": "Zip Test" }),
        },
    )
    .unwrap();

    let out_dir = tempfile::tempdir().unwrap();
    let zip_path = out_dir.path().join("nested/export.zip");
    let summary =
        export_session_html_zip(&ws, &doc.session_id, &zip_path, &ExportOptions::default())
            .unwrap();
    assert_eq!(summary.media_files_count, 1);
    assert_eq!(summary.output_path, zip_path.to_string_lossy());

    // No temp files left next to the archive
    let leftovers: Vec<_> = fs::read_dir(zip_path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(leftovers, vec!["export.zip".to_string()]);

    // Same session exported as a folder: the ZIP must hold exactly the same files.
    let folder = out_dir.path().join("folder");
    export_session_html(&ws, &doc.session_id, &folder, &ExportOptions::default()).unwrap();
    let mut folder_files: std::collections::BTreeMap<String, Vec<u8>> = Default::default();
    for entry in walkdir::WalkDir::new(&folder) {
        let entry = entry.unwrap();
        if entry.file_type().is_file() {
            let rel = entry
                .path()
                .strip_prefix(&folder)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            folder_files.insert(rel, fs::read(entry.path()).unwrap());
        }
    }

    let mut archive = ZipArchive::new(fs::File::open(&zip_path).unwrap()).unwrap();
    let mut zip_files: std::collections::BTreeMap<String, Vec<u8>> = Default::default();
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).unwrap();
        if f.is_dir() {
            continue;
        }
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).unwrap();
        zip_files.insert(f.name().to_string(), buf);
    }
    assert_eq!(
        zip_files.keys().collect::<Vec<_>>(),
        folder_files.keys().collect::<Vec<_>>()
    );
    assert!(zip_files.contains_key("index.html"));
    assert_eq!(zip_files["index/images/photo.png"], b"PNGDATA");
    for (name, bytes) in &folder_files {
        // index.html carries a random content id, so only media is compared byte for byte
        if name != "index.html" {
            assert_eq!(&zip_files[name], bytes, "{name} differs");
        }
    }

    let html = String::from_utf8(zip_files["index.html"].clone()).unwrap();
    assert!(html.contains("H5PIntegration ="));
    assert!(html.contains("index/images/photo.png"));
}

/// A session whose main library is an H5P.Video 1.6 with the given scripts/youtube.js.
fn workspace_with_video(youtube_js: &str) -> (Vec<tempfile::TempDir>, WorkspaceManager, String) {
    let user = tempfile::tempdir().unwrap();
    let lib = user.path().join("H5P.Video-1.6");
    fs::create_dir_all(lib.join("scripts")).unwrap();
    fs::write(
        lib.join("library.json"),
        r#"{"title":"Video","machineName":"H5P.Video","majorVersion":1,"minorVersion":6,
            "patchVersion":66,"runnable":1,"embedTypes":["iframe"],
            "preloadedJs":[{"path":"scripts/youtube.js"}]}"#,
    )
    .unwrap();
    fs::write(lib.join("semantics.json"), "[]").unwrap();
    fs::write(lib.join("scripts/youtube.js"), youtube_js).unwrap();
    let (core, ws) = synthetic_workspace();
    let mut paths = ws.assets.clone();
    paths.user_libraries_dir = Some(user.path().to_path_buf());
    let ws = WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    ws.apply_editor_state(
        &doc.session_id,
        SavePayload {
            main_library: "H5P.Video 1.6".into(),
            params: json!({}),
            metadata: json!({ "title": "Video" }),
        },
    )
    .unwrap();
    (vec![user, core], ws, doc.session_id)
}

#[test]
fn html_export_positions_the_youtube_iframe_through_the_public_api() {
    // As shipped up to 1.6.76, and as fixed upstream since 1.6.79.
    for source in [
        "player.g.style = \"top:0\";",
        "player.getIframe().style = \"top:0\";",
    ] {
        let (_guard, ws, session_id) = workspace_with_video(source);
        let out_dir = tempfile::tempdir().unwrap();
        export_session_html(&ws, &session_id, out_dir.path(), &ExportOptions::default()).unwrap();
        let html = fs::read_to_string(out_dir.path().join("index.html")).unwrap();
        assert!(
            html.contains("player.getIframe().style = \"top:0\";"),
            "{source}"
        );
        assert!(!html.contains("player.g.style"), "{source}");
    }
}
