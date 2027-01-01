//! Checks of content against the semantics of the installed libraries.
use h5p_core::content_check::{check_content, ContentProblem, ContentProblemKind as Kind};
use h5p_core::libraries::{scan_dir, InstalledLibrary};
use h5p_core::package::extract_h5p_package;
use h5p_core::{
    CoreAssetManifest, H5pAssetPaths, LibraryId, LibrarySet, LibraryStore, WorkspaceManager,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

const UUID: &str = "0123abcd-0123-4567-89ab-0123456789ab";

/// Libraries and a content folder in a temp folder.
struct Fixture {
    tmp: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let fx = Self {
            tmp: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(fx.tmp.path().join("libraries")).unwrap();
        fs::create_dir_all(fx.content_dir().join("images")).unwrap();
        fs::write(fx.content_dir().join("images/a.png"), "x").unwrap();
        fx
    }

    fn content_dir(&self) -> PathBuf {
        self.tmp.path().join("content")
    }

    /// `name` is `Test.Name 1.2`; dependencies are `preloadedDependencies` in the same form.
    fn library(self, name: &str, dependencies: &[&str], semantics: Option<Value>) -> Self {
        self.library_json(
            name,
            json!({ "preloadedDependencies": deps(dependencies) }),
            semantics,
        )
    }

    fn library_json(self, name: &str, extra: Value, semantics: Option<Value>) -> Self {
        let id = LibraryId::parse(name).unwrap();
        let dir = self.tmp.path().join("libraries").join(id.folder_name());
        fs::create_dir_all(&dir).unwrap();
        let mut meta = json!({
            "title": name, "machineName": id.machine_name, "majorVersion": id.major_version,
            "minorVersion": id.minor_version, "patchVersion": 0, "runnable": 1
        });
        for (k, v) in extra.as_object().unwrap() {
            meta[k] = v.clone();
        }
        fs::write(dir.join("library.json"), meta.to_string()).unwrap();
        if let Some(s) = semantics {
            fs::write(dir.join("semantics.json"), s.to_string()).unwrap();
        }
        self
    }

    fn view(&self) -> HashMap<LibraryId, InstalledLibrary> {
        scan_dir(&self.tmp.path().join("libraries")).unwrap()
    }

    fn check(&self, main: &str, params: Value) -> Vec<ContentProblem> {
        check_content(
            &LibraryId::parse(main).unwrap(),
            &params,
            &self.content_dir(),
            &self.view(),
        )
    }

    fn found(&self, main: &str, params: Value) -> Vec<(Kind, String)> {
        self.check(main, params)
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect()
    }
}

fn deps(names: &[&str]) -> Value {
    names
        .iter()
        .map(|n| {
            let id = LibraryId::parse(n).unwrap();
            json!({ "machineName": id.machine_name, "majorVersion": id.major_version, "minorVersion": id.minor_version })
        })
        .collect()
}

/// A main library with these fields and the libraries `Test.Text 1.1` and `Test.Plain 1.0`.
fn with_fields(fields: Value) -> Fixture {
    Fixture::new()
        .library("Test.Main 1.0", &[], Some(fields))
        .library(
            "Test.Text 1.1",
            &[],
            Some(json!([{ "name": "text", "type": "text", "widget": "html", "tags": ["strong"] }])),
        )
        .library("Test.Plain 1.0", &[], None)
}

/// Checks `value` in the field `f` of the given description.
fn field(mut description: Value, value: Value) -> Vec<(Kind, String)> {
    description["name"] = json!("f");
    with_fields(json!([description])).found("Test.Main 1.0", json!({ "f": value }))
}

fn at(kind: Kind, path: &str) -> Vec<(Kind, String)> {
    vec![(kind, path.to_string())]
}

// ---- libraries

#[test]
fn main_library_must_be_installed() {
    let fx = with_fields(json!([]));
    assert_eq!(
        fx.found("Test.Nope 1.0", json!({})),
        at(Kind::LibraryMissing, "")
    );
    // Another major version is no replacement.
    assert_eq!(
        fx.found("Test.Main 2.0", json!({})),
        at(Kind::LibraryMissing, "")
    );
}

#[test]
fn another_minor_version_is_reported_with_both_versions() {
    let fx = with_fields(json!([])).library("Test.Main 1.4", &[], Some(json!([])));
    let problems = fx.check("Test.Main 1.2", json!({}));
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].kind, Kind::LibraryVersionReplaced);
    assert!(problems[0].message.contains("Test.Main 1.2"));
    assert!(problems[0].message.contains("Test.Main 1.4"));
}

#[test]
fn resolve_noting_version_tells_about_another_minor() {
    let fx = with_fields(json!([])).library("Test.Main 1.4", &[], None);
    let view = fx.view();
    let get = |name: &str| {
        let id = LibraryId::parse(name).unwrap();
        let noted = LibraryStore::resolve_noting_version(&view, &id);
        assert_eq!(
            noted.map(|r| &r.library.id),
            LibraryStore::resolve(&view, &id).map(|l| &l.id)
        );
        noted.map(|r| (r.library.id.minor_version, r.other_minor))
    };
    assert_eq!(get("Test.Main 1.0"), Some((0, false)));
    assert_eq!(get("Test.Main 1.2"), Some((4, true)));
    assert_eq!(get("Test.Main 1.9"), Some((4, true)));
    assert_eq!(get("Test.Main 2.0"), None);
}

#[test]
fn sub_content_library_must_be_installed() {
    let options = json!(["Test.Text 1.0", "Test.Nope 1.0", "Test.Text 1.1"]);
    let d = json!({ "type": "library", "options": options });
    let sub = |name: &str| json!({ "library": name, "params": {} });
    assert_eq!(
        field(d.clone(), sub("Test.Nope 1.0")),
        at(Kind::LibraryMissing, "f")
    );
    assert_eq!(
        field(
            d.clone(),
            json!({ "library": "Test.Text 1.0", "params": { "text": "x" } })
        ),
        at(Kind::LibraryVersionReplaced, "f")
    );
    assert_eq!(field(d, sub("Test")), at(Kind::InvalidLibraryName, "f"));
}

#[test]
fn libraries_are_found_where_fields_cannot_be_checked() {
    let fx = with_fields(json!([]));
    let hidden = json!({ "a": [{ "library": "Test.Nope 1.0", "params": { "b": { "library": "Test.Deeper 1.0", "params": {} } } }] });
    let expected = vec![
        (Kind::LibraryMissing, "a[0]".to_string()),
        (Kind::LibraryMissing, "a[0].params.b".to_string()),
    ];
    assert_eq!(fx.found("Test.Plain 1.0", hidden.clone()), expected);
    let in_unknown_field = fx.found("Test.Main 1.0", hidden);
    assert_eq!(in_unknown_field[0], (Kind::UnknownField, "a".to_string()));
    assert_eq!(in_unknown_field[1..], expected);
}

#[test]
fn missing_dependencies_are_reported_once() {
    let fx = Fixture::new()
        .library(
            "Test.Main 1.0",
            &["Test.A 1.0", "Test.Gone 1.0", "Test.Old 1.0"],
            Some(json!([])),
        )
        .library_json(
            "Test.A 1.0",
            json!({ "preloadedDependencies": deps(&["Test.Gone 1.0", "Test.Main 1.0"]),
                "dynamicDependencies": deps(&["Test.Dynamic 1.0"]),
                "editorDependencies": deps(&["Test.Editor 1.0"]) }),
            None,
        )
        .library("Test.Old 1.2", &[], None);
    let problems = fx.check("Test.Main 1.0", json!({}));
    let named = |kind: Kind, name: &str| {
        problems
            .iter()
            .filter(|p| p.kind == kind && p.message.contains(name))
            .count()
    };
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert_eq!(named(Kind::DependencyMissing, "Test.Gone 1.0"), 1);
    assert_eq!(named(Kind::DependencyMissing, "Test.Dynamic 1.0"), 1);
    assert_eq!(named(Kind::DependencyVersionReplaced, "Test.Old 1.0"), 1);
}

#[test]
fn library_must_be_an_option_of_the_field() {
    let value = json!({ "library": "Test.Text 1.1", "params": { "text": "x" } });
    let check = |options: Value| {
        field(
            json!({ "type": "library", "options": options }),
            value.clone(),
        )
    };
    assert!(check(json!(["Test.Text 1.1"])).is_empty());
    assert!(check(json!([{ "name": "Test.Text 1.1" }])).is_empty());
    assert_eq!(
        check(json!(["Test.Plain 1.0"])),
        at(Kind::LibraryNotAllowed, "f")
    );
    // The right library in another version is not an option either.
    assert_eq!(
        check(json!(["Test.Text 1.0"])),
        at(Kind::LibraryNotAllowed, "f")
    );
}

#[test]
fn unreadable_semantics_are_reported() {
    let fx = with_fields(json!([]));
    let file = fx.tmp.path().join("libraries/Test.Main-1.0/semantics.json");
    fs::write(file, "[{").unwrap();
    assert_eq!(
        fx.found("Test.Main 1.0", json!({ "a": 1 })),
        at(Kind::SemanticsUnreadable, "")
    );
}

#[test]
fn library_without_semantics_takes_any_params() {
    let fx = with_fields(json!([]));
    assert!(fx.found("Test.Plain 1.0", json!({ "a": 1 })).is_empty());
}

// ---- fields

#[test]
fn unknown_fields_are_reported_with_path_and_library() {
    let fx = with_fields(json!([
        { "name": "items", "type": "list", "field": { "name": "item", "type": "group", "fields": [
            { "name": "action", "type": "library", "options": ["Test.Text 1.1"] },
            { "name": "x", "type": "number", "optional": true }
        ] } }
    ]));
    let params = json!({ "items": [
        { "action": { "library": "Test.Text 1.1", "params": { "text": "ok", "extra": 1 } } },
        { "action": { "library": "Test.Text 1.1", "params": { "text": "ok" } }, "y": 1 }
    ] });
    let problems = fx.check("Test.Main 1.0", params);
    let brief: Vec<_> = problems
        .iter()
        .map(|p| (p.kind, p.path.as_str(), p.library.as_str()))
        .collect();
    assert_eq!(
        brief,
        [
            (
                Kind::UnknownField,
                "items[0].action.params.extra",
                "Test.Text 1.1"
            ),
            (Kind::UnknownField, "items[1].y", "Test.Main 1.0"),
        ]
    );
}

#[test]
fn values_must_fit_the_type() {
    let fields = json!([{ "name": "a", "type": "text", "optional": true }, { "name": "b", "type": "text", "optional": true }]);
    for (description, wrong) in [
        (json!({ "type": "text" }), json!(1)),
        (json!({ "type": "number" }), json!("many")),
        (json!({ "type": "number" }), json!(true)),
        (json!({ "type": "boolean" }), json!("true")),
        (
            json!({ "type": "select", "options": [{ "value": "a" }] }),
            json!(["a"]),
        ),
        (
            json!({ "type": "select", "multiple": true, "options": [{ "value": "a" }] }),
            json!("a"),
        ),
        (
            json!({ "type": "library", "options": ["Test.Text 1.1"] }),
            json!("Test.Text 1.1"),
        ),
        (json!({ "type": "image" }), json!("images/a.png")),
        (
            json!({ "type": "file" }),
            json!([{ "path": "images/a.png" }]),
        ),
        (
            json!({ "type": "audio" }),
            json!({ "path": "images/a.png" }),
        ),
        (json!({ "type": "video" }), json!("images/a.png")),
        (json!({ "type": "group", "fields": fields }), json!("x")),
        (json!({ "type": "group", "fields": fields }), json!(["x"])),
        (
            json!({ "type": "list", "field": { "name": "i", "type": "text" } }),
            json!("x"),
        ),
    ] {
        assert_eq!(
            field(description.clone(), wrong),
            at(Kind::WrongType, "f"),
            "{description}"
        );
    }
}

#[test]
fn unknown_field_types_are_reported() {
    assert_eq!(
        field(json!({ "type": "hologram" }), json!(1)),
        at(Kind::UnknownFieldType, "f")
    );
}

#[test]
fn required_fields_need_a_value() {
    let missing = |description: Value| {
        let mut d = description;
        d["name"] = json!("f");
        with_fields(json!([d])).found("Test.Main 1.0", json!({}))
    };
    let options = json!([{ "value": "a" }]);
    for d in [
        json!({ "type": "text" }),
        json!({ "type": "number" }),
        json!({ "type": "select", "options": options }),
        json!({ "type": "library", "options": ["Test.Text 1.1"] }),
        json!({ "type": "list", "min": 1, "field": { "name": "i", "type": "text" } }),
    ] {
        assert_eq!(missing(d.clone()), at(Kind::RequiredMissing, "f"), "{d}");
        for (key, value) in [
            ("optional", json!(true)),
            ("default", json!("a")),
            ("widget", json!("none")),
            ("widget", json!("showWhen")),
            ("deprecated", json!(true)),
        ] {
            let mut relaxed = d.clone();
            relaxed[key] = value;
            assert!(missing(relaxed.clone()).is_empty(), "{relaxed}");
        }
    }
    // The editor accepts these without a value.
    for d in [
        json!({ "type": "boolean" }),
        json!({ "type": "image" }),
        json!({ "type": "file" }),
        json!({ "type": "audio" }),
        json!({ "type": "video" }),
        json!({ "type": "list", "field": { "name": "i", "type": "text" } }),
    ] {
        assert!(missing(d.clone()).is_empty(), "{d}");
    }
    // A missing group counts as an empty one.
    let fields =
        json!([{ "name": "a", "type": "text" }, { "name": "b", "type": "text", "default": "b" }]);
    assert_eq!(
        missing(json!({ "type": "group", "fields": fields })),
        at(Kind::RequiredMissing, "f.a")
    );
    assert!(missing(json!({ "type": "group", "optional": true, "fields": fields })).is_empty());
    assert!(field(
        json!({ "type": "group", "optional": true, "fields": fields }),
        json!({ "b": "x" })
    )
    .is_empty());
}

#[test]
fn empty_values_count_as_missing() {
    let html = json!({ "type": "text", "widget": "html", "tags": ["img", "p"] });
    for (d, value) in [
        (json!({ "type": "text" }), json!(" ")),
        (json!({ "type": "text" }), Value::Null),
        (json!({ "type": "number" }), json!("")),
        (html.clone(), json!("<div></div>")),
        (json!({ "type": "library", "options": [] }), json!({})),
        (
            json!({ "type": "library", "options": [] }),
            json!({ "params": {} }),
        ),
    ] {
        assert_eq!(
            field(d.clone(), value),
            at(Kind::RequiredMissing, "f"),
            "{d}"
        );
        let mut optional = d.clone();
        optional["optional"] = json!(true);
        assert!(field(optional, json!("")).len() <= 1);
    }
    assert!(field(html, json!("<p><img src=\"images/a.png\"></p>")).is_empty());
}

#[test]
fn optional_library_field_may_be_empty_or_incomplete() {
    let d = json!({ "type": "library", "optional": true, "options": ["Test.Text 1.1"] });
    for value in [
        json!({}),
        json!([]),
        Value::Null,
        json!({ "params": {} }),
        json!({ "library": "Test.Text 1.1", "params": {}, "metadata": {}, "subContentId": UUID }),
    ] {
        assert!(field(d.clone(), value.clone()).is_empty(), "{value}");
    }
}

#[test]
fn choices() {
    let options = json!([
        { "value": "a" }, { "value": 2 },
        { "type": "optgroup", "label": "More", "options": [{ "value": "c" }] }
    ]);
    let one = json!({ "type": "select", "options": options });
    for ok in [json!("a"), json!("2"), json!(2), json!("c")] {
        assert!(field(one.clone(), ok).is_empty());
    }
    assert_eq!(field(one.clone(), json!("x")), at(Kind::InvalidChoice, "f"));
    assert_eq!(field(one.clone(), json!("")), at(Kind::InvalidChoice, "f"));
    let many = json!({ "type": "select", "multiple": true, "options": options });
    assert!(field(many.clone(), json!(["a", "c"])).is_empty());
    assert_eq!(
        field(many, json!(["a", "x"])),
        at(Kind::InvalidChoice, "f[1]")
    );
    let mut optional = one;
    optional["optional"] = json!(true);
    assert!(field(optional.clone(), json!("")).is_empty());
    assert_eq!(field(optional, json!("x")), at(Kind::InvalidChoice, "f"));
    // The editor fills in the options of these.
    let dynamic = json!({ "type": "select", "widget": "dynamicCheckboxes", "multiple": true });
    assert!(field(dynamic, json!(["0", "1"])).is_empty());
}

#[test]
fn list_length() {
    let d = json!({ "type": "list", "min": 1, "max": 2, "field": { "name": "i", "type": "text" } });
    assert!(field(d.clone(), json!(["a", "b"])).is_empty());
    assert_eq!(field(d.clone(), json!([])), at(Kind::TooFewItems, "f"));
    assert_eq!(
        field(d, json!(["a", "b", "c"])),
        at(Kind::TooManyItems, "f")
    );
}

#[test]
fn number_limits() {
    let d = json!({ "type": "number", "min": "-5", "max": 10, "step": 5, "decimals": 0 });
    for ok in [json!(-5), json!(0), json!(10), json!("5")] {
        assert!(field(d.clone(), ok).is_empty());
    }
    assert_eq!(
        field(d.clone(), json!(-10)),
        at(Kind::NumberOutOfRange, "f")
    );
    assert_eq!(field(d.clone(), json!(15)), at(Kind::NumberOutOfRange, "f"));
    assert_eq!(field(d, json!(3)), at(Kind::NumberOffStep, "f"));
    let d = json!({ "type": "number", "decimals": 2 });
    assert!(field(d.clone(), json!(0.29)).is_empty());
    assert!(field(d.clone(), json!(1234567.89)).is_empty());
    assert_eq!(field(d, json!(0.125)), at(Kind::TooManyDecimals, "f"));
    // Without `decimals`, coordinates and the like are not rounded.
    assert!(field(json!({ "type": "number" }), json!(33.3333)).is_empty());
}

#[test]
fn text_length() {
    let d = json!({ "type": "text", "maxLength": 3 });
    assert!(field(d.clone(), json!("äöü")).is_empty());
    // The editor stores plain text with entities; the length is that of the text.
    assert!(field(d.clone(), json!("a&amp;b")).is_empty());
    assert_eq!(field(d, json!("abcd")), at(Kind::TextTooLong, "f"));
}

#[test]
fn text_pattern() {
    let d = |re: Value| json!({ "type": "text", "optional": true, "regexp": re });
    let url = json!({ "pattern": "^http[s]?://.+", "modifiers": "i" });
    assert!(field(d(url.clone()), json!("HTTPS://example.org/?a=1&amp;b")).is_empty());
    assert!(field(d(url.clone()), json!("")).is_empty());
    assert_eq!(
        field(d(url), json!("example.org")),
        at(Kind::TextPatternMismatch, "f")
    );
    let quotes = json!({ "pattern": "^\"a\"$" });
    assert!(field(d(quotes), json!("&quot;a&quot;")).is_empty());
    // Patterns that can't be evaluated here are not a problem of the content.
    for unsupported in [
        json!({ "pattern": "^(?!a).*$" }),
        json!({ "pattern": "a", "modifiers": "A" }),
    ] {
        assert!(field(d(unsupported), json!("abc")).is_empty());
    }
}

#[test]
fn html_tags() {
    let d = |tags: Value| json!({ "type": "text", "widget": "html", "tags": tags });
    let ok = "<div><span>a</span><p>b<br/></p></div><!-- <x> --> 1 < 2 > 0 <3";
    assert!(field(d(json!([])), json!(ok)).is_empty());
    for (tags, html) in [
        (json!(["b"]), "<strong>a</strong>"),
        (json!(["i"]), "<em>a</em>"),
        (json!(["ol"]), "<ol><li>a</li></ol>"),
        (json!(["del"]), "<s>a</s>"),
        (json!(["strike"]), "<s>a</s>"),
        (json!(["h2"]), "<H2 class=\"x\">a</H2>"),
        (
            json!(["table"]),
            "<figure><table><colgroup><col></colgroup><thead><tr><th>a</th></tr></thead><tbody><tr><td>b</td></tr></tbody></table><figcaption>c</figcaption></figure>",
        ),
    ] {
        assert!(field(d(tags), json!(html)).is_empty(), "{html}");
        assert_eq!(
            field(d(json!([])), json!(html)),
            at(Kind::TagNotAllowed, "f"),
            "{html}"
        );
    }
    let fx = with_fields(json!([{ "name": "f", "type": "text", "tags": ["strong"] }]));
    let problems = fx.check(
        "Test.Main 1.0",
        json!({ "f": "a<script>b</script><h2>c</h2><script>" }),
    );
    assert_eq!(problems.len(), 1);
    assert!(problems[0].message.contains("h2, script"), "{problems:?}");
}

#[test]
fn plain_text_may_contain_any_character() {
    let d = json!({ "type": "text" });
    for text in ["a < b & c > d", "<b>shown as written</b>", "&lt;b&gt;"] {
        assert!(field(d.clone(), json!(text)).is_empty());
    }
}

// ---- media

#[test]
fn media_files_must_exist() {
    let image = json!({ "type": "image" });
    for ok in [
        json!({ "path": "images/a.png", "mime": "image/png", "width": 1, "height": 1, "copyright": { "license": "U" },
            "originalImage": { "path": "images/a.png", "mime": "image/png", "width": 1, "height": 1 } }),
        json!({ "path": "images/a.png#tmp" }),
        json!({ "path": "https://example.org/a.png" }),
        json!({}),
        Value::Null,
    ] {
        assert!(field(image.clone(), ok.clone()).is_empty(), "{ok}");
    }
    assert_eq!(
        field(image.clone(), json!({ "path": "images/b.png" })),
        at(Kind::MediaFileMissing, "f.path")
    );
    assert_eq!(
        field(
            image,
            json!({ "path": "images/a.png", "originalImage": { "path": "images/b.png" } })
        ),
        at(Kind::MediaFileMissing, "f.originalImage.path")
    );
    let video = json!({ "type": "video", "extraAttributes": ["metadata"] });
    let sources = json!([
        { "path": "https://youtu.be/x", "mime": "video/YouTube", "copyright": { "license": "U" }, "aspectRatio": "16:9",
          "metadata": { "qualityName": "HD" } },
        { "path": "videos/a.mp4", "mime": "video/mp4" }
    ]);
    assert_eq!(
        field(video, sources),
        at(Kind::MediaFileMissing, "f[1].path")
    );
}

#[test]
fn media_paths_must_stay_in_the_content_folder() {
    for path in [
        "../a.png",
        "/etc/passwd",
        "C:\\a.png",
        "file:///etc/passwd",
        "images/../../a.png",
    ] {
        assert_eq!(
            field(json!({ "type": "file" }), json!({ "path": path })),
            at(Kind::UnsafeMediaPath, "f.path"),
            "{path}"
        );
    }
}

#[test]
fn unknown_attributes_of_media_are_reported() {
    assert_eq!(
        field(
            json!({ "type": "image" }),
            json!({ "path": "images/a.png", "alt": "x" })
        ),
        at(Kind::UnknownField, "f.alt")
    );
    assert_eq!(
        field(
            json!({ "type": "image" }),
            json!({ "path": "images/a.png", "copyright": { "license": "Mine" } })
        ),
        at(Kind::InvalidChoice, "f.copyright.license")
    );
}

// ---- special cases of H5P content

#[test]
fn group_with_one_field_holds_the_value_itself() {
    let single =
        json!({ "type": "group", "fields": [{ "name": "a", "type": "number", "max": 5 }] });
    assert!(field(single.clone(), json!(5)).is_empty());
    assert_eq!(
        field(single.clone(), json!(6)),
        at(Kind::NumberOutOfRange, "f")
    );
    assert_eq!(
        field(single.clone(), json!({ "a": 5 })),
        at(Kind::WrongType, "f")
    );
    let list = json!({ "type": "list", "field": { "name": "i", "type": "group", "fields": [{ "name": "a", "type": "number", "max": 5 }] } });
    assert_eq!(
        field(list, json!([1, 9])),
        at(Kind::NumberOutOfRange, "f[1]")
    );
}

#[test]
fn group_that_is_sub_content_keeps_its_field_names() {
    let d = json!({ "type": "group", "isSubContent": true, "fields": [{ "name": "a", "type": "number" }] });
    assert!(field(d.clone(), json!({ "a": 1, "subContentId": UUID })).is_empty());
    assert_eq!(
        field(d, json!({ "a": 1, "b": 1 })),
        at(Kind::UnknownField, "f.b")
    );
}

#[test]
fn metadata_and_ids_beside_a_library_are_known() {
    let d = json!({ "type": "library", "options": ["Test.Text 1.1"] });
    let mut value = json!({
        "library": "Test.Text 1.1", "params": { "text": "x" }, "subContentId": UUID,
        "metadata": { "contentType": "Text", "license": "CC BY", "licenseVersion": "4.0", "title": "T", "extraTitle": "T",
            "defaultLanguage": "en", "authors": [{ "name": "A", "role": "Author" }], "yearFrom": 1999,
            "changes": [{ "date": "01-01-20 10:00:00", "author": "A", "log": "L" }] }
    });
    assert!(field(d.clone(), value.clone()).is_empty());
    value["metadata"] = json!([]);
    assert!(field(d.clone(), value.clone()).is_empty());
    value["metadata"] = json!({ "license": "Mine" });
    value["size"] = json!(1);
    assert_eq!(
        field(d, value),
        vec![
            (Kind::InvalidChoice, "f.metadata.license".to_string()),
            (Kind::UnknownField, "f.size".to_string())
        ]
    );
}

#[test]
fn empty_objects_and_lists_may_be_swapped() {
    let fx = with_fields(json!([
        { "name": "g", "type": "group", "fields": [{ "name": "a", "type": "boolean" }, { "name": "b", "type": "boolean" }] },
        { "name": "l", "type": "list", "field": { "name": "i", "type": "text" } }
    ]));
    assert!(fx
        .found("Test.Main 1.0", json!({ "g": [], "l": {} }))
        .is_empty());
    assert!(fx.found("Test.Main 1.0", json!([])).is_empty());
}

#[test]
fn leftovers_of_the_official_editor_are_known() {
    let fx = with_fields(json!([])).library(
        "H5P.DragQuestion 1.14",
        &[],
        Some(json!([
            { "name": "zones", "type": "list", "field": { "name": "zone", "type": "group", "fields": [
                { "name": "x", "type": "number" }, { "name": "y", "type": "number" }
            ] } },
            { "name": "behaviour", "type": "group", "fields": [
                { "name": "a", "type": "boolean" }, { "name": "b", "type": "boolean" }
            ] }
        ])),
    );
    let zone =
        |library: &str| json!({ "zones": [{ "x": 1, "y": 1, "type": { "library": library } }] });
    let main = "H5P.DragQuestion 1.14";
    assert!(fx
        .found(main, zone("H5P.DragQuestionDropzone 0.1"))
        .is_empty());
    assert_eq!(
        fx.found(main, zone("Test.Text 1.1")),
        at(Kind::UnknownField, "zones[0].type")
    );
    let removed = json!({ "behaviour": { "showSolutionsRequiresInput": true } });
    assert!(fx.found(main, removed.clone()).is_empty());
    assert_eq!(
        fx.found("Test.Main 1.0", removed),
        at(Kind::UnknownField, "behaviour")
    );
}

#[test]
fn defaults_of_the_semantics_are_accepted() {
    // The editor stores the default, even one that is missing from the options.
    let d = json!({ "type": "select", "default": "x", "options": [{ "value": "a" }] });
    assert!(field(d.clone(), json!("x")).is_empty());
    assert_eq!(field(d, json!("y")), at(Kind::InvalidChoice, "f"));
    // `field` in the default of a size tells the widget which image to follow.
    let fields =
        json!([{ "name": "width", "type": "number" }, { "name": "height", "type": "number" }]);
    let size = json!({ "width": 1, "height": 1, "field": "background" });
    let mut d = json!({ "type": "group", "widget": "dimensions", "fields": fields });
    assert!(field(d.clone(), size.clone()).is_empty());
    d["widget"] = json!("other");
    assert_eq!(field(d, size), at(Kind::UnknownField, "f.field"));
}

#[test]
fn metadata_is_checked_inside_an_unknown_part_too() {
    let d = json!({ "type": "library", "options": ["Test.Plain 1.0"] });
    let inner = json!({ "library": "Test.Text 1.1", "params": {}, "metadata": { "license": "U", "title": "T" } });
    let value =
        json!({ "library": "Test.Plain 1.0", "params": {}, "metadata": { "other": inner } });
    assert_eq!(field(d, value), at(Kind::UnknownField, "f.metadata.other"));
}

#[test]
fn common_fields_and_importance_change_nothing() {
    let d = json!({ "type": "text", "common": true, "importance": "low", "default": "Check" });
    assert!(field(d, json!("Check")).is_empty());
}

#[test]
fn problems_serialise_in_camel_case_and_quote_no_content() {
    let fx = with_fields(json!([{ "name": "f", "type": "text", "maxLength": 3 }]));
    let problems = fx.check("Test.Main 1.0", json!({ "f": "private words" }));
    let value = serde_json::to_value(&problems).unwrap();
    assert_eq!(value[0]["kind"], "textTooLong");
    assert_eq!(value[0]["path"], "f");
    assert_eq!(value[0]["library"], "Test.Main 1.0");
    assert!(!value[0]["message"].as_str().unwrap().contains("private"));
}

// ---- open documents

fn workspace(fx: &Fixture) -> WorkspaceManager {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let paths = H5pAssetPaths {
        core_dir: root.join("core"),
        editor_dir: root.join("editor"),
        classic_libraries_dir: fx.tmp.path().join("libraries"),
        v128_libraries_dir: None,
        user_libraries_dir: None,
        mathjax_dir: None,
    };
    WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap()
}

fn package(fx: &Fixture, main: &str, dependencies: &[&str], content: Value) -> PathBuf {
    let path = fx.tmp.path().join("in.h5p");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    let h5p = json!({ "title": "T", "language": "en", "mainLibrary": main, "embedTypes": ["iframe"],
        "preloadedDependencies": deps(dependencies) });
    for (name, body) in [("h5p.json", h5p), ("content/content.json", content)] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body.to_string().as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

#[test]
fn open_documents_can_be_checked() {
    let fx = with_fields(json!([{ "name": "a", "type": "image" }]));
    let ws = workspace(&fx);
    let kinds = |id: &str| -> Vec<Kind> {
        let problems = ws.check_session_content(id).unwrap();
        problems.iter().map(|p| p.kind).collect()
    };
    let content = json!({ "a": { "path": "images/gone.png" }, "b": 1 });
    let file = package(&fx, "Test.Main", &["Test.Main 1.0"], content);
    let doc = ws.open_h5p(&file, LibrarySet::V128).unwrap();
    assert_eq!(
        kinds(&doc.session_id),
        [Kind::MediaFileMissing, Kind::UnknownField]
    );
    // Without its library, or without the version of it, a file still opens.
    let file = package(&fx, "Test.Nope", &["Test.Nope 1.0"], json!({}));
    let doc = ws.open_h5p(&file, LibrarySet::V128).unwrap();
    assert_eq!(kinds(&doc.session_id), [Kind::LibraryMissing]);
    let file = package(&fx, "Test.Main", &[], json!({}));
    let doc = ws.open_h5p(&file, LibrarySet::V128).unwrap();
    assert_eq!(kinds(&doc.session_id), [Kind::InvalidLibraryName]);
    let blank = ws.create_new(LibrarySet::V128).unwrap();
    assert!(kinds(&blank.session_id).is_empty());
    assert!(ws.check_session_content("nope").is_err());
}

// ---- real packages

/// Checks real packages against the libraries they contain, merged over the bundled ones: those in
/// `tests/fixtures` and in the folder named by `H5P_CHECK_PACKAGES`. `H5P_CHECK_LIBRARIES` may name
/// a folder with more libraries, for packages that bring none and need newer ones.
///
/// None may have a problem, apart from a `comments` field in the copyright of media files: some
/// tools write it, but H5P has no such field and removes it.
#[test]
#[ignore = "requires the H5P libraries in assets/h5p and packages in tests/fixtures"]
fn real_packages_have_no_problems() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut bundled = scan_dir(&root.join("assets/h5p/libraries-v128")).unwrap();
    if let Some(more) = std::env::var_os("H5P_CHECK_LIBRARIES") {
        bundled.extend(scan_dir(Path::new(&more)).unwrap());
    }
    let mut folders = vec![root.join("tests/fixtures")];
    folders.extend(std::env::var_os("H5P_CHECK_PACKAGES").map(PathBuf::from));
    let mut checked = 0;
    let mut failed = Vec::new();
    for package in folders.iter().flat_map(|f| packages_in(f)) {
        let name = package.file_name().unwrap().to_string_lossy().to_string();
        let tmp = tempfile::tempdir().unwrap();
        let extracted = match extract_h5p_package(&package, tmp.path()) {
            Ok(extracted) => extracted,
            Err(err) => {
                println!("{name}: not checked, {err}");
                continue;
            }
        };
        let mut view = bundled.clone();
        view.extend(extracted.embedded_libraries);
        let main = extracted.h5p_json.main_library_id().expect("main library");
        let content_dir = tmp.path().join("content");
        let start = Instant::now();
        let problems = check_content(&main, &extracted.content_json, &content_dir, &view);
        println!(
            "{name}: {} problems, {:.1?}",
            problems.len(),
            start.elapsed()
        );
        for p in &problems {
            println!("    {:?} {} [{}] {}", p.kind, p.path, p.library, p.message);
        }
        checked += 1;
        let known = |p: &ContentProblem| {
            p.kind == Kind::UnknownField && p.path.ends_with(".copyright.comments")
        };
        if !problems.iter().all(known) {
            failed.push(name);
        }
    }
    assert!(checked > 0, "no packages found");
    assert!(failed.is_empty(), "packages with problems: {failed:?}");
}

fn packages_in(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "h5p"))
        .collect();
    found.sort();
    found
}
