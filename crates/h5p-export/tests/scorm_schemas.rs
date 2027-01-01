//! `imsmanifest.xml` and `metadata.xml` against the schemas that lie next to them in the package.
//! Needs `xmllint` (macOS, `libxml2-utils` on Linux); without it only the parts that need no
//! schema run.
use h5p_export::scorm::{build_imsmanifest_xml, build_metadata_xml};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Returns the errors `xmllint` reports, or nothing if it is not installed.
fn schema_errors(file: &str, xml: &str, schema: &str) -> Option<String> {
    let tmp = tempfile::tempdir().unwrap();
    let schemas = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/scorm12");
    for entry in fs::read_dir(schemas).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "xsd") {
            fs::copy(&path, tmp.path().join(path.file_name().unwrap())).unwrap();
        }
    }
    fs::write(tmp.path().join(file), xml).unwrap();
    let run = Command::new("xmllint")
        .current_dir(tmp.path())
        .args(["--nonet", "--noout", "--schema", schema, file])
        .output();
    match run {
        Ok(output) if output.status.success() => Some(String::new()),
        Ok(output) => Some(String::from_utf8_lossy(&output.stderr).into_owned()),
        Err(_) => {
            eprintln!("xmllint is not installed, {file} is not checked against {schema}");
            None
        }
    }
}

fn assert_valid(file: &str, xml: &str, schema: &str) {
    if let Some(errors) = schema_errors(file, xml, schema) {
        assert!(errors.is_empty(), "{errors}\n{xml}");
    }
}

const TEXTS: [&str; 4] = [
    "Plain",
    "Quiz <1> & \"zwei\" – 三 😀",
    "",
    "control \u{b} \u{1} \u{ffff} characters",
];

#[test]
fn metadata_is_valid() {
    for text in TEXTS {
        for language in [
            "en",
            "de-DE",
            "zh-hans",
            "de_DE",
            "",
            "not a language",
            "x-none",
        ] {
            let xml = build_metadata_xml(text, language, text, 12_345);
            assert_valid("metadata.xml", &xml, "imsmd_rootv1p2p1.xsd");
        }
    }
}

#[test]
fn manifest_is_valid() {
    // This schema imports the one of the manifest itself.
    for text in TEXTS {
        let files = ["index.html".to_string(), "images/a & b.png".to_string()];
        for mastery in [0, 100] {
            let xml = build_imsmanifest_xml("package 1", text, text, mastery, &files);
            assert_valid("imsmanifest.xml", &xml, "adlcp_rootv1p2.xsd");
        }
    }
}

/// The check has to notice errors in both files, or the tests above say nothing.
#[test]
fn the_schemas_find_errors() {
    let metadata = build_metadata_xml("T", "en", "A", 1).replace("<centity>", "<centity><x/>");
    let manifest =
        build_imsmanifest_xml("i", "o", "t", 80, &[]).replace("<resources>", "<resources><x/>");
    for (file, xml, schema) in [
        ("metadata.xml", metadata, "imsmd_rootv1p2p1.xsd"),
        ("imsmanifest.xml", manifest, "adlcp_rootv1p2.xsd"),
    ] {
        if let Some(errors) = schema_errors(file, &xml, schema) {
            assert!(errors.contains("validity error"), "{file}: {errors}");
        }
    }
}

#[test]
fn the_author_has_a_role() {
    let xml = build_metadata_xml("T", "en", "A", 1);
    let block = xml.split("<contribute>").nth(1).unwrap();
    let block: String = block
        .split("</contribute>")
        .next()
        .unwrap()
        .split_whitespace()
        .collect();
    assert!(
        block.starts_with(
            "<role><source><langstringxml:lang=\"x-none\">LOMv1.0</langstring></source>\
             <value><langstringxml:lang=\"x-none\">Author</langstring></value></role><centity>"
        ),
        "{block}"
    );
}
