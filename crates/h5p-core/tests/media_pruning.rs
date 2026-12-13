use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use serde_json::json;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

fn synthetic_workspace() -> WorkspaceManager {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: root.join("libraries"),
        v128_libraries_dir: Some(root.join("libraries-v128")),
        user_libraries_dir: None,
        mathjax_dir: None,
    };
    let manifest = CoreAssetManifest::embedded_v128().expect("manifest should parse");
    WorkspaceManager::new(paths, manifest).expect("synthetic workspace init")
}

fn list_content_files(archive_path: &Path) -> BTreeSet<String> {
    let f = File::open(archive_path).expect("open zip");
    let mut zip = ZipArchive::new(f).expect("read zip");
    let mut out = BTreeSet::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).expect("zip entry");
        if !entry.is_dir() && entry.name().starts_with("content/") {
            out.insert(entry.name().to_string());
        }
    }
    out
}

#[tokio::test]
async fn referenced_image_kept_and_pruned_from_archive_only_when_removed() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let out_path = tmp.path().join("media.h5p");

    let content_dir = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir();
    let img_path = content_dir.join("images/photo.png");
    fs::create_dir_all(img_path.parent().unwrap()).unwrap();
    fs::write(&img_path, b"png-bytes").unwrap();
    // Top-level file directly inside content/ must always be kept
    fs::write(content_dir.join("config.json"), b"{}").unwrap();

    // 1. Save with reference to images/photo.png -> image is included
    ws.save_session(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({
                "image": { "path": "images/photo.png" }
            }),
            metadata: json!({ "title": "With Image" }),
        },
        Some(out_path.clone()),
    )
    .await
    .unwrap();

    let files_with = list_content_files(&out_path);
    assert!(files_with.contains("content/content.json"));
    assert!(files_with.contains("content/config.json"));
    assert!(files_with.contains("content/images/photo.png"));

    // 2. Remove reference from params -> omitted from archive, STILL present in work dir
    ws.save_session(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({ "text": "Image removed" }),
            metadata: json!({ "title": "Without Image" }),
        },
        Some(out_path.clone()),
    )
    .await
    .unwrap();

    let files_without = list_content_files(&out_path);
    assert!(files_without.contains("content/content.json"));
    assert!(files_without.contains("content/config.json"));
    assert!(!files_without.contains("content/images/photo.png"));
    assert!(
        img_path.is_file(),
        "pruned media must NOT be deleted from the session work directory"
    );

    // 3. Re-add reference (simulating undo) -> image is included again
    ws.save_session(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({
                "image": { "path": "images/photo.png" }
            }),
            metadata: json!({ "title": "Restored Image" }),
        },
        Some(out_path.clone()),
    )
    .await
    .unwrap();
    assert!(list_content_files(&out_path).contains("content/images/photo.png"));
}

#[tokio::test]
async fn media_path_embedded_inside_longer_html_string_is_kept() {
    let ws = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let out_path = tmp.path().join("html_media.h5p");

    let content_dir = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir();
    let inline_img = content_dir.join("images/diagram.svg");
    let orphan_img = content_dir.join("images/orphan.svg");
    fs::create_dir_all(inline_img.parent().unwrap()).unwrap();
    fs::write(&inline_img, b"<svg/>").unwrap();
    fs::write(&orphan_img, b"<svg/>").unwrap();

    ws.save_session(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({
                "html": "<p>Look at <img src=\"images/diagram.svg\" alt=\"diagram\"></p>"
            }),
            metadata: json!({ "title": "HTML Embedded Media" }),
        },
        Some(out_path.clone()),
    )
    .await
    .unwrap();

    let files = list_content_files(&out_path);
    assert!(files.contains("content/images/diagram.svg"));
    assert!(!files.contains("content/images/orphan.svg"));
    assert!(orphan_img.is_file());
}

#[tokio::test]
#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]
async fn unedited_real_fixtures_prune_zero_content_files() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("crate lives under crates/h5p-core")
        .to_path_buf();
    let assets_root = std::env::var("H5P_STUDIO_ASSETS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo_root.join("assets/h5p"));
    let fixtures_dir = repo_root.join("tests/fixtures");

    let paths = H5pAssetPaths::discover(&[assets_root], None).expect("assets discovered");
    let manifest = CoreAssetManifest::embedded_v128().expect("manifest parses");
    let ws = WorkspaceManager::new(paths, manifest).expect("workspace init");

    let fixtures = [
        "TEST_M01_Guess_1.h5p",
        "TEST_M01_FillBlanks.h5p",
        "TEST_M01_Quiz.h5p",
        "TEST_M01_SlideDeck.h5p",
    ];
    let tmp = tempfile::tempdir().unwrap();

    for name in fixtures {
        let path = fixtures_dir.join(name);
        assert!(path.is_file(), "Missing fixture at {}", path.display());
        let before = list_content_files(&path);

        let opened = ws.open_h5p(&path, LibrarySet::V128).unwrap();
        let (main_lib, params, metadata) = {
            let s_arc = ws.get_session(&opened.session_id).unwrap();
            let s = s_arc.read();
            (
                s.h5p_json.main_library_id().unwrap().ubername(),
                s.content_json.clone(),
                s.h5p_json.to_editor_metadata(),
            )
        };

        let out_path = tmp.path().join(name);
        ws.save_session(
            &opened.session_id,
            SavePayload {
                main_library: main_lib,
                params,
                metadata,
            },
            Some(out_path.clone()),
        )
        .await
        .unwrap();

        let after = list_content_files(&out_path);
        println!(
            "[PRUNE] {name}: before={} after={}",
            before.len(),
            after.len()
        );
        assert_eq!(
            after, before,
            "Unedited fixture {name} unexpectedly pruned files!"
        );
    }
}
