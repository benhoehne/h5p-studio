//! `imsmanifest.xml` and `metadata.xml` against the schemas that lie next to them in the package.
//! Needs `xmllint` (macOS, `libxml2-utils` on Linux); without it only the parts that need no
//! schema run. Strict versions of it refuse `imsmd_rootv1p2p1.xsd`: optional elements are followed by
//! one of any name there, which XML Schema 1.0 doesn't allow.
use h5p_export::scorm::{build_imsmanifest_xml, build_metadata_xml};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

/// Exit code of `xmllint` for a schema it can't compile.
const SCHEMA_NOT_COMPILED: i32 = 5;

/// What a run of `xmllint` says about the file: its errors (empty: valid), or why nothing was checked.
fn read_result(code: Option<i32>, stderr: &str, must_check: bool) -> Result<String, String> {
    match code {
        Some(0) => Ok(String::new()),
        Some(SCHEMA_NOT_COMPILED) if !must_check => {
            Err("schema not usable with this xmllint, not checked".to_string())
        }
        _ if stderr.trim().is_empty() => Ok(format!("xmllint failed without a message: {code:?}")),
        _ => Ok(stderr.to_string()),
    }
}

/// Returns the errors `xmllint` reports, or nothing if the file could not be checked. On Linux, a
/// schema that doesn't compile is an error: the check has to run there.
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
    let result = match run {
        Ok(output) => read_result(
            output.status.code(),
            &String::from_utf8_lossy(&output.stderr),
            cfg!(target_os = "linux"),
        ),
        Err(_) => Err("xmllint is not installed, not checked".to_string()),
    };
    result
        .map_err(|reason| {
            // Not `eprintln!`: the output of a test that passes is hidden.
            let _ = writeln!(std::io::stderr(), "{file}, {schema}: {reason}");
        })
        .ok()
}

/// Returns false if the file could not be checked.
fn assert_valid(file: &str, xml: &str, schema: &str) -> bool {
    let errors = schema_errors(file, xml, schema);
    if let Some(errors) = &errors {
        assert!(errors.is_empty(), "{errors}\n{xml}");
    }
    errors.is_some()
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
            if !assert_valid("metadata.xml", &xml, "imsmd_rootv1p2p1.xsd") {
                return;
            }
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
            if !assert_valid("imsmanifest.xml", &xml, "adlcp_rootv1p2.xsd") {
                return;
            }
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

#[test]
fn a_schema_that_does_not_compile_fails_only_where_the_check_has_to_run() {
    let broken = "WXS schema a.xsd failed to compile";
    let elsewhere = read_result(Some(SCHEMA_NOT_COMPILED), broken, false);
    assert!(elsewhere.unwrap_err().contains("not checked"));
    assert_eq!(
        read_result(Some(SCHEMA_NOT_COMPILED), broken, true),
        Ok(broken.to_string())
    );
    for must_check in [true, false] {
        assert_eq!(
            read_result(Some(0), "a warning", must_check),
            Ok(String::new())
        );
        assert!(!read_result(Some(1), "", must_check).unwrap().is_empty());
        // An invalid file, and a run that ended without an exit code.
        for code in [Some(3), None] {
            assert_eq!(
                read_result(code, "an error", must_check),
                Ok("an error".to_string())
            );
        }
    }
}
