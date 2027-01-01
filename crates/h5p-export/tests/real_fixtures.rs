use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use h5p_export::{export_session_html, export_session_scorm12, ExportOptions};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::process::Command;
use zip::ZipArchive;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn real_workspace() -> WorkspaceManager {
    let assets_root = repo_root().join("assets/h5p");
    let paths = H5pAssetPaths::discover(&[assets_root], None).expect(
        "real assets/h5p must exist; run scripts/fetch-h5p-core.sh and sync-libraries-v128.sh",
    );
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    WorkspaceManager::new(paths, manifest).expect("real workspace init")
}

/// The `../fonts/<file>` references in the HTML whose library has that file, as
/// `<Library>/fonts/<file>` (query and fragment cut off). The heading of each inlined stylesheet
/// names its library; the library is looked up in the version the export uses.
fn font_urls_not_inlined(ws: &WorkspaceManager, session_id: &str, html: &str) -> Vec<String> {
    let session = ws.get_session(session_id).unwrap();
    let view = session.read().library_view.clone();
    let lib_dir = |heading: &str| {
        let (name, version) = heading.split_once(' ')?;
        let mut numbers = version.split('.').map(|n| n.parse::<u32>().ok());
        let (major, minor) = (numbers.next()??, numbers.next()??);
        view.values()
            .find(|lib| {
                (
                    lib.id.machine_name.as_str(),
                    lib.id.major_version,
                    lib.id.minor_version,
                ) == (name, major, minor)
            })
            .map(|lib| lib.dir.clone())
    };
    let left = html.match_indices("../fonts/").filter_map(|(i, m)| {
        let file: String = html[i + m.len()..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            .collect();
        let from = html[..i].rfind("* From: ")? + "* From: ".len();
        let heading = html[from..].lines().next()?.trim();
        let font = lib_dir(heading)?.join("fonts").join(&file);
        font.is_file().then(|| format!("{heading}/fonts/{file}"))
    });
    left.collect()
}

#[test]
#[ignore = "needs real H5P Core 1.28 assets and fixtures; run scripts/ first"]
fn export_all_four_real_fixtures_to_html_and_scorm12_with_xsd_and_nesting_checks() {
    let ws = real_workspace();
    let fixtures_dir = repo_root().join("tests/fixtures");
    let fixtures = [
        ("TEST_M01_FillBlanks.h5p", true),
        ("TEST_M01_Guess_1.h5p", true),
        ("TEST_M01_Quiz.h5p", false),
        ("TEST_M01_SlideDeck.h5p", true),
    ];

    let out_root = tempfile::tempdir().unwrap();
    let opts = ExportOptions {
        mastery_score: 75,
        brand_color: Some("#0d7f86".into()),
        brand_font: Some("inherit".into()),
        ..ExportOptions::default()
    };

    let mut with_font_icons = 0;
    for (filename, expects_media) in fixtures {
        let pkg_path = fixtures_dir.join(filename);
        assert!(
            pkg_path.is_file(),
            "Missing fixture: {} (run scripts/sync-fixtures.sh)",
            pkg_path.display()
        );
        let stem = filename.trim_end_matches(".h5p");
        let doc = ws.open_h5p(&pkg_path, LibrarySet::V128).unwrap();

        // 1. Standalone HTML export
        let html_dir = out_root.path().join(stem).join("HTML");
        let html_summary = export_session_html(&ws, &doc.session_id, &html_dir, &opts).unwrap();
        let html = fs::read_to_string(html_dir.join("index.html")).unwrap();
        assert!(html.contains("H5PIntegration ="));
        assert!(html.contains("--h5p-theme-main-cta-base: #0d7f86;"));
        // Verify Core 1.28 nested CSS / theme button rules survive intact
        assert!(
            html.contains(".h5p-theme-button") || html.contains("--h5p-theme-"),
            "{filename}: Core 1.28 theme CSS missing"
        );
        // Every `../fonts/<file>` url() that points to a font the library ships (at
        // `<Library>/fonts/<file>`) must be inlined. url()s to fonts that no library ships at
        // that place stay as they are: H5P.SlideDeck-1.0's SlideDeck.css refers to
        // `../fonts/source-sans-pro-v13-latin-*`, but the package ships those under dist/fonts/.
        with_font_icons += usize::from(html.contains("* From: H5P.FontIcons 1.0."));
        let not_inlined = font_urls_not_inlined(&ws, &doc.session_id, &html);
        assert!(
            not_inlined.is_empty(),
            "{filename}: ../fonts/ url() to existing font files remained in HTML: {not_inlined:?}"
        );
        if expects_media {
            assert!(
                html_summary.media_files_count > 0,
                "{filename}: expected exported media files"
            );
            assert!(html_dir.join("index").is_dir());
        } else {
            assert_eq!(html_summary.media_files_count, 0);
        }

        // 2. SCORM 1.2 ZIP export + XSD validation
        let scorm_zip = out_root
            .path()
            .join(stem)
            .join("SCORM")
            .join(format!("{stem}.zip"));
        let scorm_summary =
            export_session_scorm12(&ws, &doc.session_id, &scorm_zip, &opts).unwrap();
        assert_eq!(
            scorm_summary.media_files_count,
            html_summary.media_files_count
        );

        let extract_dir = out_root.path().join(format!("{stem}_scorm_extracted"));
        fs::create_dir_all(&extract_dir).unwrap();
        let mut archive = ZipArchive::new(File::open(&scorm_zip).unwrap()).unwrap();
        let mut zip_names = HashSet::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let name = entry.name().to_string();
            zip_names.insert(name.clone());
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).unwrap();
            let dst = extract_dir.join(&name);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(dst, buf).unwrap();
        }
        for req in [
            "index.html",
            "SCORM_API_wrapper.js",
            "h5p-adaptor.js",
            "imsmanifest.xml",
            "metadata.xml",
            "adlcp_rootv1p2.xsd",
            "ims_xml.xsd",
            "imscp_rootv1p1p2.xsd",
            "imsmd_rootv1p2p1.xsd",
        ] {
            assert!(
                zip_names.contains(req),
                "{filename}: SCORM ZIP missing {req}"
            );
        }

        let wrapper_xsd = r#"<?xml version="1.0" encoding="utf-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:import namespace="http://www.imsproject.org/xsd/imscp_rootv1p1p2" schemaLocation="imscp_rootv1p1p2.xsd"/>
  <xs:import namespace="http://www.adlnet.org/xsd/adlcp_rootv1p2" schemaLocation="adlcp_rootv1p2.xsd"/>
</xs:schema>"#;
        fs::write(extract_dir.join("_scorm12_wrapper.xsd"), wrapper_xsd).unwrap();
        let output = Command::new("xmllint")
            .current_dir(&extract_dir)
            .args([
                "--noout",
                "--schema",
                "_scorm12_wrapper.xsd",
                "imsmanifest.xml",
            ])
            .output()
            .expect("xmllint must run");
        assert!(
            output.status.success(),
            "{filename}: imsmanifest.xml failed XSD validation: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        println!(
            "[GOLDEN EXPORT OK] {filename}: html={} KB, scorm_zip={} KB, media={}",
            html_summary.html_bytes / 1024,
            fs::metadata(&scorm_zip).unwrap().len() / 1024,
            scorm_summary.media_files_count
        );
    }
    assert!(
        with_font_icons > 0,
        "test setup: no fixture uses FontIcons, the font check would pass vacuously"
    );
}
