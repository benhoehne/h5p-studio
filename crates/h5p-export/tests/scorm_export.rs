use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use h5p_export::scorm::{build_imsmanifest_xml, to_xml_id};
use h5p_export::{export_session_scorm12, ExportOptions};
use serde_json::json;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::process::Command;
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
        fs::write(&p, "/* stub css */").unwrap();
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
fn manifest_xml_sanitizes_ids_preserves_zero_mastery_and_orders_metadata() {
    assert_eq!(to_xml_id("123 My Org!"), "_123_My_Org_");
    let xml = build_imsmanifest_xml(
        "99pkg",
        "Acme & Co <Learning>",
        "Quiz & \"Blanks\"",
        0,
        &[
            "SCORM_API_wrapper.js".into(),
            "h5p-adaptor.js".into(),
            "index.html".into(),
        ],
    );
    assert!(xml.contains("identifier=\"_99pkg\""));
    assert!(xml.contains("organization identifier=\"Acme___Co__Learning_\""));
    assert!(xml.contains("<title>Quiz &amp; &quot;Blanks&quot;</title>"));
    assert!(xml.contains("<adlcp:masteryscore>0</adlcp:masteryscore>"));
    let meta_pos = xml
        .find("<adlcp:location>metadata.xml</adlcp:location>")
        .unwrap();
    let mastery_pos = xml
        .find("<adlcp:masteryscore>0</adlcp:masteryscore>")
        .unwrap();
    assert!(meta_pos < mastery_pos);
}

#[test]
fn export_session_scorm12_produces_valid_zip_and_passes_xmllint_xsd() {
    let (_guard, ws) = synthetic_workspace();
    let doc = ws.create_new(LibrarySet::V128).unwrap();

    let content_dir = ws
        .get_session(&doc.session_id)
        .unwrap()
        .read()
        .content_dir();
    fs::create_dir_all(content_dir.join("images")).unwrap();
    fs::write(content_dir.join("images/diagram.png"), b"PNGDATA").unwrap();

    ws.apply_editor_state(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Main 1.1".into(),
            params: json!({
                "text": "SCORM Content",
                "image": { "path": "images/diagram.png" }
            }),
            metadata: json!({
                "title": "SCORM Lesson <1>",
                "authors": [{ "name": "123 Team", "role": "Author" }]
            }),
        },
    )
    .unwrap();

    let out_tmp = tempfile::tempdir().unwrap();
    let zip_path = out_tmp.path().join("lesson.zip");
    let opts = ExportOptions {
        mastery_score: 80,
        ..ExportOptions::default()
    };
    let summary = export_session_scorm12(&ws, &doc.session_id, &zip_path, &opts).unwrap();
    assert_eq!(summary.media_files_count, 1);
    assert!(zip_path.is_file());

    let mut archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
    let mut names = HashSet::new();
    let extract_dir = out_tmp.path().join("extracted");
    fs::create_dir_all(&extract_dir).unwrap();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        let name = entry.name().to_string();
        names.insert(name.clone());
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).unwrap();
        let dst = extract_dir.join(&name);
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(dst, buf).unwrap();
    }

    for required in [
        "index.html",
        "SCORM_API_wrapper.js",
        "h5p-adaptor.js",
        "imsmanifest.xml",
        "metadata.xml",
        "adlcp_rootv1p2.xsd",
        "ims_xml.xsd",
        "imscp_rootv1p1p2.xsd",
        "imsmd_rootv1p2p1.xsd",
        "images/diagram.png",
    ] {
        assert!(names.contains(required), "SCORM ZIP missing `{required}`");
    }

    let wrapper = fs::read_to_string(extract_dir.join("SCORM_API_wrapper.js")).unwrap();
    assert!(wrapper.contains("Copyright (c) Philip Hutchison"));
    assert!(wrapper.contains("MIT-style license: http://pipwerks.mit-license.org/"));

    let index_html = fs::read_to_string(extract_dir.join("index.html")).unwrap();
    assert!(index_html.contains("SCORM_API_wrapper.js"));
    assert!(index_html.contains("h5p-adaptor.js"));
    assert!(index_html.contains("images/diagram.png"));
    assert!(!index_html.contains("index/images/diagram.png"));

    let wrapper_xsd = r#"<?xml version="1.0" encoding="utf-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:import namespace="http://www.imsproject.org/xsd/imscp_rootv1p1p2" schemaLocation="imscp_rootv1p1p2.xsd"/>
  <xs:import namespace="http://www.adlnet.org/xsd/adlcp_rootv1p2" schemaLocation="adlcp_rootv1p2.xsd"/>
</xs:schema>"#;
    fs::write(extract_dir.join("_scorm12_wrapper.xsd"), wrapper_xsd).unwrap();

    if let Ok(output) = Command::new("xmllint")
        .current_dir(&extract_dir)
        .args([
            "--noout",
            "--schema",
            "_scorm12_wrapper.xsd",
            "imsmanifest.xml",
        ])
        .output()
    {
        assert!(
            output.status.success(),
            "xmllint XSD validation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn scorm12_adaptor_runtime_behavior_against_mock_lms() {
    let Ok(node_check) = Command::new("node").arg("--version").output() else {
        return;
    };
    if !node_check.status.success() {
        return;
    }

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/scorm12");
    let script = format!(
        r#"
const fs = require('fs');
const vm = require('vm');
const store = {{ 'cmi.student_data.mastery_score': '75', 'cmi.core.lesson_status': 'not attempted' }};
let initialized = false, committed = 0, finished = false;
const API = {{
  LMSInitialize: () => {{ initialized = true; return 'true'; }},
  LMSGetValue: (k) => (k in store ? String(store[k]) : ''),
  LMSSetValue: (k, v) => {{ store[k] = String(v); return 'true'; }},
  LMSCommit: () => {{ committed += 1; return 'true'; }},
  LMSFinish: () => {{ finished = true; return 'true'; }},
  LMSGetLastError: () => '0',
  LMSGetErrorString: () => '',
  LMSGetDiagnostic: () => ''
}};
const listeners = {{}};
const xapiHandlers = [];
const sandbox = {{
  API,
  performance: {{ now: () => 65300 }},
  document: {{ readyState: 'complete' }},
  H5PIntegration: {{}},
  H5P: {{ externalDispatcher: {{ on: (ev, fn) => {{ if (ev === 'xAPI') xapiHandlers.push(fn); }} }} }},
  addEventListener: (ev, fn) => {{ (listeners[ev] ||= []).push(fn); }}
}};
sandbox.window = sandbox;
sandbox.self = sandbox;
sandbox.top = sandbox;
sandbox.parent = sandbox;
const ctx = vm.createContext(sandbox);
vm.runInContext(fs.readFileSync({wrapper:?}, 'utf8'), ctx);
vm.runInContext(fs.readFileSync({adaptor:?}, 'utf8'), ctx);

if (!initialized) throw new Error('LMSInitialize not called');
if (sandbox.H5PIntegration.reportingIsEnabled !== true) throw new Error('reportingIsEnabled not set');

xapiHandlers[0]({{ data: {{ statement: {{ object: {{ definition: {{ extensions: {{ 'http://h5p.org/x-api/h5p-subContentId': 'abc' }} }} }}, result: {{ score: {{ scaled: 1 }}, completion: true }} }} }} }});
if (store['cmi.core.score.raw']) throw new Error('subContentId statement should be ignored');

xapiHandlers[0]({{ data: {{ statement: {{ result: {{ score: {{ scaled: 0.5 }}, completion: false }} }} }} }});
if (store['cmi.core.score.raw'] !== '50') throw new Error('expected score 50, got ' + store['cmi.core.score.raw']);
if (store['cmi.core.lesson_status'] !== 'incomplete') throw new Error('expected incomplete');

xapiHandlers[0]({{ data: {{ statement: {{ result: {{ score: {{ scaled: 0.8 }}, completion: true }} }} }} }});
if (store['cmi.core.score.raw'] !== '80') throw new Error('expected score 80');
if (store['cmi.core.lesson_status'] !== 'passed') throw new Error('expected passed');

xapiHandlers[0]({{ data: {{ statement: {{ result: {{ score: {{ scaled: 0.2 }}, completion: false }} }} }} }});
if (store['cmi.core.score.raw'] !== '80') throw new Error('score should not downgrade');
if (store['cmi.core.lesson_status'] !== 'passed') throw new Error('status should not downgrade');

if (!/^\d{{4}}:\d{{2}}:\d{{2}}\.\d{{2}}$/.test(store['cmi.core.session_time'])) {{
  throw new Error('invalid session_time: ' + store['cmi.core.session_time']);
}}

(listeners.pagehide || []).forEach((fn) => fn());
if (!finished) throw new Error('LMSFinish not called on pagehide');
if (committed < 3) throw new Error('expected commits');
"#,
        wrapper = assets_dir.join("SCORM_API_wrapper.js"),
        adaptor = assets_dir.join("h5p-adaptor.js"),
    );

    let out = Command::new("node").args(["-e", &script]).output().unwrap();
    assert!(
        out.status.success(),
        "SCORM 1.2 adaptor JS test failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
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
fn scorm_export_positions_the_youtube_iframe_through_the_public_api() {
    // As shipped up to 1.6.76, and as fixed upstream since 1.6.79.
    for source in [
        "player.g.style = \"top:0\";",
        "player.getIframe().style = \"top:0\";",
    ] {
        let (_guard, ws, session_id) = workspace_with_video(source);
        let out = tempfile::tempdir().unwrap();
        let zip_path = out.path().join("video.zip");
        export_session_scorm12(&ws, &session_id, &zip_path, &ExportOptions::default()).unwrap();
        let mut html = String::new();
        ZipArchive::new(File::open(&zip_path).unwrap())
            .unwrap()
            .by_name("index.html")
            .unwrap()
            .read_to_string(&mut html)
            .unwrap();
        assert!(
            html.contains("player.getIframe().style = \"top:0\";"),
            "{source}"
        );
        assert!(!html.contains("player.g.style"), "{source}");
    }
}
