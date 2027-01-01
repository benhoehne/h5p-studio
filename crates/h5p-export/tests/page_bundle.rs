//! The page of an export (`build_export_bundle`), on small packages made up for each test.
use h5p_core::libraries::scan_dir;
use h5p_core::{CoreAssetManifest, H5pAssetPaths, H5pJson};
use h5p_export::bundle::{build_export_bundle, BundledExport, TemplateKind};
use h5p_export::{ExportError, ExportOptions};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn write(path: PathBuf, bytes: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// A core of two scripts and two stylesheets, a content folder and the library `Test.Main 1.2`.
struct Package {
    tmp: tempfile::TempDir,
    manifest: CoreAssetManifest,
    h5p: Value,
    content: Value,
}

impl Package {
    fn new() -> Self {
        let mut manifest = CoreAssetManifest::embedded_v128().unwrap();
        manifest.player_core_scripts = vec!["js/one.js".into(), "js/two.js".into()];
        manifest.core_styles = vec!["styles/one.css".into(), "styles/two.css".into()];
        let package = Self {
            tmp: tempfile::tempdir().unwrap(),
            manifest,
            h5p: json!({
                "title": "Title", "language": "en", "mainLibrary": "Test.Main",
                "preloadedDependencies": [
                    { "machineName": "Test.Main", "majorVersion": 1, "minorVersion": 2 }
                ]
            }),
            content: json!({}),
        };
        for (file, text) in [
            ("js/one.js", "/* core js one */"),
            ("js/two.js", "/* core js two */"),
            ("styles/one.css", "/* core css one */"),
            ("styles/two.css", "/* core css two */"),
        ] {
            write(package.path("core").join(file), text);
        }
        package.library("Test.Main", json!({}));
        package.file("Test.Main", "main.js", "/* main js */");
        package.file("Test.Main", "main.css", "/* main css */");
        fs::create_dir_all(package.path("content")).unwrap();
        package
    }

    fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    /// Writes the library.json of version 1.2.3 with `main.js` and `main.css` preloaded.
    fn library(&self, name: &str, extra: Value) {
        let mut meta = json!({
            "title": name, "machineName": name, "majorVersion": 1, "minorVersion": 2,
            "patchVersion": 3, "runnable": 1,
            "preloadedJs": [{ "path": "main.js" }], "preloadedCss": [{ "path": "main.css" }]
        });
        for (key, value) in extra.as_object().unwrap() {
            meta[key.as_str()] = value.clone();
        }
        self.file(name, "library.json", meta.to_string());
    }

    fn file(&self, library: &str, rel: &str, bytes: impl AsRef<[u8]>) {
        let dir = self.path("libraries").join(format!("{library}-1.2"));
        write(dir.join(rel), bytes);
    }

    fn media(&self, rel: &str) {
        write(self.path("content").join(rel), "MEDIA");
    }

    fn try_build(
        &self,
        options: &ExportOptions,
        template: TemplateKind,
    ) -> Result<BundledExport, ExportError> {
        let assets = H5pAssetPaths {
            core_dir: self.path("core"),
            editor_dir: self.path("editor"),
            classic_libraries_dir: self.path("libraries"),
            v128_libraries_dir: None,
            user_libraries_dir: None,
            mathjax_dir: None,
        };
        let h5p: H5pJson = serde_json::from_value(self.h5p.clone()).unwrap();
        let view = scan_dir(&self.path("libraries")).unwrap();
        build_export_bundle(
            &assets,
            &self.manifest,
            &h5p,
            &self.content,
            &self.path("content"),
            &view,
            options,
            template,
        )
    }

    fn build_with(&self, options: &ExportOptions, template: TemplateKind) -> BundledExport {
        self.try_build(options, template).unwrap()
    }

    fn build(&self) -> BundledExport {
        self.build_with(&ExportOptions::default(), TemplateKind::HtmlExternal)
    }

    fn error(&self) -> ExportError {
        self.try_build(&ExportOptions::default(), TemplateKind::HtmlExternal)
            .unwrap_err()
    }
}

/// The `H5PIntegration` of a page.
fn integration(html: &str) -> Value {
    let start = html.find("H5PIntegration = ").unwrap() + "H5PIntegration = ".len();
    let end = start + html[start..].find(";\n</script>").unwrap();
    serde_json::from_str(&html[start..end]).unwrap()
}

fn content_settings(bundle: &BundledExport) -> Value {
    integration(&bundle.html)["contents"][format!("cid-{}", bundle.content_id)].clone()
}

fn params(bundle: &BundledExport) -> Value {
    let text = content_settings(bundle)["jsonContent"].clone();
    serde_json::from_str(text.as_str().unwrap()).unwrap()
}

/// The embedded library files: path and data: URL.
fn library_files(html: &str) -> serde_json::Map<String, Value> {
    let marker = "var h5pStudioLibraryFiles=";
    let Some(at) = html.find(marker) else {
        return serde_json::Map::new();
    };
    let start = at + marker.len();
    let end = start + html[start..].find(";\n</script>").unwrap();
    serde_json::from_str(&html[start..end]).unwrap()
}

fn assert_order(html: &str, parts: &[&str]) {
    let mut from = 0;
    for part in parts {
        let at = html[from..]
            .find(part)
            .unwrap_or_else(|| panic!("`{part}` is missing or too early"));
        from += at + part.len();
    }
}

/// Reads the script elements of a page as an HTML parser does and runs them in a small stand-in for
/// a browser. `H5P` has the parts of core that the page script touches.
const BROWSER: &str = r#"
const assert = require('assert');
const vm = require('vm');
const html = require('fs').readFileSync(process.argv[2], 'utf8');

// Texts of the script elements, including the "double escaped" state after <!-- and <script.
function scripts(text) {
  text = text.replace(/<style>[^]*?<\/style[\s\/>]/gi, ''); // no tags in there
  const found = [];
  const open = /<script(?: src="[^"]*")?>/g;
  let start;
  while ((start = open.exec(text))) {
    const token = /<!--|-->|<(\/?)script(?=[\t\n\f\r \/>])/gi;
    token.lastIndex = open.lastIndex;
    let escaped = false, twice = false, match;
    for (;;) {
      match = token.exec(text);
      assert(match, 'script element without end');
      if (match[0] === '<!--') escaped = true;
      else if (match[0] === '-->') escaped = twice = false;
      else if (!match[1]) twice = twice || escaped;
      else if (twice) twice = false;
      else break;
    }
    found.push(text.slice(open.lastIndex, match.index));
    open.lastIndex = match.index;
  }
  return found;
}

function page({ href = 'https://host.test/index.html', framed = false, title = 'Title', instances = [] } = {}) {
  const listeners = {}, triggered = [];
  const url = new URL(href);
  const box = {
    URL, URLSearchParams, console, triggered, innerWidth: 800,
    location: { href, search: url.search, protocol: url.protocol, host: url.host },
    document: { baseURI: href, title },
    addEventListener: (type, listener) => { listeners[type] = listener; },
    fire: (type) => listeners[type] && listeners[type](),
    H5P: { isFramed: framed, instances, trigger: (instance, type) => triggered.push([instance, type]) },
  };
  box.window = box;
  vm.createContext(box);
  box.errors = [];
  for (const code of scripts(html)) {
    try { vm.runInContext(code, box); } catch (e) { box.errors.push(e); }
  }
  box.content = Object.values(box.H5PIntegration.contents)[0];
  return box;
}
"#;

/// Runs `cases` with the page. Everything goes through files: Windows limits the command line.
fn run_in_node(html: &str, cases: &str) {
    let node = Command::new("node").arg("--version").output();
    if !node.is_ok_and(|out| out.status.success()) {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let test = tmp.path().join("test.cjs");
    let page = tmp.path().join("index.html");
    fs::write(&page, html).unwrap();
    fs::write(&test, format!("{BROWSER}\n{cases}\n")).unwrap();
    let out = Command::new("node").arg(&test).arg(&page).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn page_has_what_core_looks_for() {
    let bundle = Package::new().build();
    let html = &bundle.html;
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<html lang=\"en\" class=\"h5p-iframe\">"));
    assert!(html.contains("<meta charset=\"utf-8\">"));
    assert!(html.contains("name=\"viewport\""));
    assert!(html.contains("<title>Title</title>"));
    assert!(html.contains(&format!(
        "<div class=\"h5p-content\" data-content-id=\"{}\"></div>",
        bundle.content_id
    )));
    assert!(bundle
        .content_id
        .starts_with(|c: char| c.is_ascii_alphabetic()));
    assert!(bundle.content_id.chars().all(|c| c.is_ascii_alphanumeric()));
    assert_ne!(bundle.content_id, Package::new().build().content_id);

    let settings = integration(html);
    assert_eq!(settings["saveFreq"], false);
    assert_eq!(settings["postUserStatistics"], false);
    assert!(settings.get("user").is_none());
    assert_eq!(settings["l10n"]["H5P"]["embed"], "Embed");
    assert_eq!(content_settings(&bundle)["library"], "Test.Main 1.2");
    assert_eq!(content_settings(&bundle)["metadata"]["title"], "Title");
}

#[test]
fn hostile_texts_stay_texts() {
    let evil = "</title><script>evil()</script>\"'<!--&\u{2028}";
    let mut package = Package::new();
    package.h5p["title"] = json!(evil);
    package.h5p["authors"] = json!([{ "name": evil, "role": "Author" }]);
    package.content = json!({ "text": evil });
    package.library(
        "Test.Main",
        json!({ "author": "*/ evil() /*", "license": "MIT\n*/</script><script>evil()//" }),
    );
    let options = ExportOptions {
        language: "de\"><script>evil()</script>".into(),
        extra_css: Some("a{content:'</STYLE ><script>evil()</script>'}".into()),
        ..ExportOptions::default()
    };
    let bundle = package.build_with(&options, TemplateKind::HtmlExternal);
    assert_eq!(bundle.title, evil);
    assert_eq!(bundle.author, evil.trim());
    assert_eq!(bundle.language, options.language);
    assert_eq!(params(&bundle)["text"], evil);

    let html = &bundle.html;
    assert!(html.contains("<title>&lt;/title&gt;&lt;script&gt;evil()&lt;/script&gt;&quot;"));
    assert!(html.contains("<html lang=\"de&quot;&gt;&lt;script&gt;evil()&lt;/script&gt;\""));
    assert!(html.contains("<\\/STYLE >"));
    assert_eq!(
        html.matches("<style>").count(),
        html.to_lowercase().matches("</style").count()
    );
    run_in_node(
        html,
        r#"
const box = page();
assert.deepStrictEqual(box.errors, []); // evil() is not defined, a call would show up here
"#,
    );
}

#[test]
fn library_code_keeps_its_meaning_and_its_element() {
    let package = Package::new();
    package.file(
        "Test.Main",
        "main.js",
        r#"var texts = ['</script>', '</SCRIPT >', '\</script>', `<!-- ${1 + 1} <script>`, '<!--<script src="a">', '<Script\t>'];
var found = [/<\/script>/i.test('</script>'), /[</script>]/.test('/'), /<!--<script>/u.test('<!--<script>')];
var last = 'open' // no line break after this"#,
    );
    package.library(
        "Test.Main",
        json!({ "preloadedJs": [{ "path": "main.js" }, { "path": "bad.js" }, { "path": "next.js" }] }),
    );
    package.file("Test.Main", "bad.js", "var broken = (1 + /* never closed");
    package.file(
        "Test.Main",
        "next.js",
        "\u{feff}(function () { next = 1; })()",
    );
    package.file(
        "Test.Main",
        "main.css",
        "a{content:'</StYlE>'} /* never closed",
    );
    let html = package.build().html;
    assert!(!html.contains("</StYlE>"));
    run_in_node(
        &html,
        r#"
const box = page();
assert.deepStrictEqual([...box.texts], ['</script>', '</SCRIPT >', '</script>', '<!-- 2 <script>', '<!--<script src="a">', '<Script\t>']);
assert.deepStrictEqual([...box.found], [true, true, true]);
assert.strictEqual(box.last, 'open');
assert.strictEqual(box.next, 1);
assert.strictEqual(box.errors.length, 1);
assert.strictEqual(box.errors[0].name, 'SyntaxError');
assert(box.H5P.getPath, 'the page script did not run');
"#,
    );
}

#[test]
fn styles_and_scripts_keep_their_order() {
    let package = Package::new();
    package.library(
        "Test.Main",
        json!({ "preloadedDependencies": [
            { "machineName": "Test.Dep", "majorVersion": 1, "minorVersion": 2 }
        ] }),
    );
    package.library("Test.Dep", json!({}));
    package.file("Test.Dep", "main.js", "/* dep js */");
    package.file("Test.Dep", "main.css", "/* dep css */");
    package.file("Test.Dep", "sounds/a.mp3", "SOUND");
    let options = ExportOptions {
        extra_css: Some("/* extra css */".into()),
        brand_color: Some("#0d7f86".into()),
        ..ExportOptions::default()
    };
    let html = package.build_with(&options, TemplateKind::Scorm12).html;
    assert_order(
        &html,
        &[
            "/* core css one */",
            "/* core css two */",
            "/* dep css */",
            "/* main css */",
            "/* extra css */",
            "--h5p-theme-main-cta-base: #0d7f86;",
        ],
    );
    assert_order(
        &html,
        &[
            "H5PIntegration = ",
            "/* core js one */",
            "/* core js two */",
            "/* dep js */",
            "/* main js */",
            "var h5pStudioLibraryFiles=",
            "<script src=\"SCORM_API_wrapper.js\"></script>",
            "<script src=\"h5p-adaptor.js\"></script>",
            "<body>",
        ],
    );
    let plain = package.build().html;
    assert!(!plain.contains("SCORM_API_wrapper.js"));
    assert!(!plain.contains("h5p-adaptor.js"));
}

#[test]
fn layout_follows_the_options() {
    let package = Package::new();
    let html = |options: ExportOptions| {
        package
            .build_with(&options, TemplateKind::HtmlExternal)
            .html
    };
    let centred = html(ExportOptions {
        margin_x: 7,
        margin_y: 9,
        max_width: None,
        ..ExportOptions::default()
    });
    assert!(centred.contains("padding: 9px 7px;"));
    assert!(centred.contains("margin: 0 auto;"));
    assert!(centred.contains("max-width: 1200px;"));
    let wide = html(ExportOptions {
        max_width: Some(640),
        restrict_width_and_center: false,
        ..ExportOptions::default()
    });
    assert!(!wide.contains("max-width: 640px"));
    assert!(!wide.contains("max-width: 1200px"));
}

#[test]
fn texts_and_full_screen_button_follow_package_and_options() {
    let mut package = Package::new();
    package.h5p["language"] = json!("de");
    package.h5p["title"] = json!("  ");
    package.library("Test.Main", json!({ "fullscreen": 1 }));
    let options = ExportOptions {
        language: " ".into(),
        ..ExportOptions::default()
    };
    let bundle = package.build_with(&options, TemplateKind::HtmlExternal);
    assert_eq!(bundle.language, "de");
    assert_eq!(bundle.title, "Untitled H5P");
    assert_eq!(bundle.author, "H5P Studio");
    assert!(bundle.html.contains("<title>Untitled H5P</title>"));
    assert_ne!(
        integration(&bundle.html)["l10n"]["H5P"]["fullscreen"],
        "Fullscreen"
    );
    assert_eq!(content_settings(&bundle)["fullScreen"], "1");
    assert_eq!(content_settings(&Package::new().build())["fullScreen"], "0");
}

#[test]
fn media_paths_point_to_the_files_of_both_kinds_of_page() {
    let mut package = Package::new();
    for file in [
        "images/b.png",
        "images/a.png",
        "videos/100% #1.mp4",
        "top.png",
    ] {
        package.media(file);
    }
    package.content = json!({
        "list": [{ "path": "images/b.png" }, { "deep": { "path": "/images/a.png#tmp" } }],
        "again": { "path": "images/b.png" },
        "odd": { "path": "videos/100% #1.mp4" },
        "top": { "path": "top.png", "nested": { "path": "top.png" } },
        "others": [
            { "path": "https://host.test/images/a.png" }, { "path": "//host.test/a.png" },
            { "path": "data:image/png;base64,AA==" }, { "path": "images/none.png" },
            { "path": "../content/top.png" }, { "path": "images" }, { "path": 5 },
            { "file": "top.png" }
        ]
    });
    for (template, prefix) in [
        (TemplateKind::HtmlExternal, "index/"),
        (TemplateKind::Scorm12, ""),
    ] {
        let bundle = package.build_with(&ExportOptions::default(), template);
        assert_eq!(
            bundle.content_files,
            [
                "images/a.png",
                "images/b.png",
                "top.png",
                "videos/100% #1.mp4"
            ]
        );
        let found = params(&bundle);
        let path = |pointer: &str| {
            found
                .pointer(pointer)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        };
        assert_eq!(path("/list/0/path"), format!("{prefix}images/b.png"));
        assert_eq!(path("/list/1/deep/path"), format!("{prefix}images/a.png"));
        assert_eq!(path("/again/path"), format!("{prefix}images/b.png"));
        assert_eq!(path("/top/nested/path"), format!("{prefix}top.png"));
        // An address: # and % of the file name are escaped.
        assert_eq!(path("/odd/path"), format!("{prefix}videos/100%25 %231.mp4"));
        assert_eq!(found["others"], package.content["others"]);
    }
}

#[test]
fn get_path_gives_an_address_that_loads() {
    run_in_node(
        &Package::new().build().html,
        r#"
const id = 'h5p1';
for (const [href, folder] of [
  ['file:///C:/my%20files/index.html', 'file:///C:/my%20files/'],
  ['file:///Users/a/out/index.html?x=/y/#z/', 'file:///Users/a/out/'],
  ['https://host.test/courses/one/index.html?embed=true', 'https://host.test/courses/one/'],
  ['https://host.test/courses/one/', 'https://host.test/courses/one/'],
]) {
  for (const framed of [false, true]) {
    const { H5P, errors, content } = page({ href, framed });
    assert.deepStrictEqual(errors, []);
    assert.strictEqual(H5P.getPath('index/images/a.png', id), folder + 'index/images/a.png');
    assert.strictEqual(H5P.getPath('index/images/a.png'), folder + 'index/images/a.png');
    assert.strictEqual(H5P.getPath('index/100%25 %231.png'), folder + 'index/100%25 %231.png');
    assert.strictEqual(content.contentUrl + '/', folder);
    for (const other of ['https://x.test/a.png', 'HTTP://x.test/a.png', '//x.test/a.png', 'data:image/png;base64,AA==', 'blob:null/1']) {
      assert.strictEqual(H5P.getPath(other, id), other);
      assert.strictEqual(H5P.getPath(other), other);
    }
  }
}
"#,
    );
}

#[test]
fn bar_offers_only_what_the_options_ask_for() {
    let package = Package::new();
    for (rights, embed, template, frame, shows_embed) in [
        (false, false, TemplateKind::HtmlExternal, false, false),
        (true, false, TemplateKind::HtmlExternal, true, false),
        (false, true, TemplateKind::HtmlExternal, true, true),
        (false, true, TemplateKind::Scorm12, false, false),
        (true, true, TemplateKind::Scorm12, true, false),
    ] {
        let options = ExportOptions {
            show_rights: rights,
            show_embed: embed,
            ..ExportOptions::default()
        };
        let bundle = package.build_with(&options, template);
        assert_eq!(
            content_settings(&bundle)["displayOptions"],
            json!({
                "frame": frame, "copyright": rights, "embed": shows_embed,
                "export": false, "copy": false, "icon": false
            })
        );
    }
}

#[test]
fn embed_code_holds_the_address_of_the_open_page() {
    let options = ExportOptions {
        show_embed: true,
        ..ExportOptions::default()
    };
    let html = Package::new()
        .build_with(&options, TemplateKind::HtmlExternal)
        .html;
    run_in_node(
        &html,
        r#"
// As core's embed dialog does it.
function shown(options) {
  const { content, errors } = page(options);
  assert.deepStrictEqual(errors, []);
  assert.strictEqual(content.displayOptions.embed, true);
  return (content.embedCode + content.resizeCode).replace(':w', 640).replace(':h', 400);
}
function attribute(code, name) {
  const text = new RegExp(' ' + name + '="([^"]*)"').exec(code)[1];
  assert(!/[<>']/.test(text), text);
  return text.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, '&');
}
for (const [href, source] of [
  ['https://host.test/a/index.html', 'https://host.test/a/index.html?embed=true'],
  ['https://host.test/a/?x=1&y=%26#part', 'https://host.test/a/?x=1&y=%26&embed=true#part'],
  ['https://host.test/:w/:h/it\'s"$&<b>?q=":w', 'https://host.test/:w/:h/it\'s"$&<b>?q=":w&embed=true'],
  ['file:///C:/my%20files/index.html#a?b', 'file:///C:/my%20files/index.html?embed=true#a?b'],
]) {
  const title = 'A "title" & <more> :w :h';
  const code = shown({ href, title });
  assert(/^<iframe [^<>]*><\/iframe>$/.test(code), code);
  assert.strictEqual(attribute(code, 'src'), source);
  assert.strictEqual(attribute(code, 'title'), title);
  assert.strictEqual(attribute(code, 'width'), '640');
  assert.strictEqual(attribute(code, 'height'), '400');
  assert.strictEqual(attribute(code, 'frameborder'), '0');
  assert(code.includes('allowfullscreen'));
}
for (const search of ['?embed=true', '?a=b&embed=true', '?embed=true&a=b#c']) {
  assert.strictEqual(page({ href: 'https://host.test/' + search }).content.displayOptions.embed, false, search);
}
for (const search of ['?embed=false', '?embedded=true', '#embed=true']) {
  assert.strictEqual(page({ href: 'https://host.test/' + search }).content.displayOptions.embed, true, search);
}
"#,
    );
}

#[test]
fn content_in_a_frame_follows_the_width_of_the_frame() {
    run_in_node(
        &Package::new().build().html,
        r#"
const box = page({ framed: true, instances: ['content'] });
box.fire('resize');
assert.deepStrictEqual(box.triggered, []);
box.innerWidth = 400;
box.fire('resize');
assert.deepStrictEqual(box.triggered, [['content', 'resize']]);
// Core does it itself when there is no frame.
const top = page({ instances: ['content'] });
top.innerWidth = 400;
top.fire('resize');
assert.deepStrictEqual(top.triggered, []);
"#,
    );
}

const SVG_FONT: &str = "<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"><metadata>Font</metadata>\
    <defs><font id=\"f\"><font-face units-per-em=\"1792\"/><glyph unicode=\"a\" d=\"M0 0\"/></font></defs></svg>";

#[test]
fn later_files_are_those_a_script_may_ask_for() {
    let package = Package::new();
    package.library(
        "Test.Main",
        json!({
            "preloadedJs": [{ "path": "dist/main.js" }],
            "preloadedCss": [{ "path": "dist/main.css" }]
        }),
    );
    package.file("Test.Main", "dist/main.js", "load('named.png')");
    package.file(
        "Test.Main",
        "dist/main.css",
        "a{background:url(named.png)} b{background:url(style-only.png)} @font-face{src:url(f.woff)}",
    );
    let needed = [
        "sounds/ok.mp3",
        "assets/pic.svg",
        "video/a.mp4",
        "data/words.json",
        "data/words.txt",
        "js/locale/de.js",
        "js/language/de.js",
        "export.docx",
        "dist/named.png",
        "names/it's 100% #1 \u{e4}.svg",
        "unknown.xyz",
    ];
    for file in needed {
        package.file("Test.Main", file, "<svg><path d='M0'/></svg>");
    }
    for file in [
        "main.js.map",
        "semantics.json",
        "upgrades.js",
        "presave.js",
        "icon.svg",
        "language/de.json",
        "README.md",
        "LICENSE",
        "license.txt",
        "dist/main.js.LICENSE.txt",
        "fix.patch",
        "package-lock.json",
        "webpack.config.js",
        ".gitignore",
        "src/pic.png",
        "dist/f.woff",
        "dist/unused.woff2",
        "dist/style-only.png",
    ] {
        package.file("Test.Main", file, "NOT NEEDED");
    }
    package.file("Test.Main", "fonts/f.svg", SVG_FONT);

    let html = package.build().html;
    let found = library_files(&html);
    // `main.js` and `main.css` of the package template are not preloaded here.
    let mut expected: Vec<String> = needed
        .iter()
        .chain(&["main.js", "main.css"])
        .map(|file| format!("Test.Main-1.2/{file}"))
        .collect();
    expected.sort();
    let mut names: Vec<String> = found.keys().cloned().collect();
    names.sort();
    assert_eq!(names, expected);
    assert!(found["Test.Main-1.2/sounds/ok.mp3"]
        .as_str()
        .unwrap()
        .starts_with("data:audio/mpeg;base64,"));
}

#[test]
fn fonts_come_along_if_a_script_writes_font_rules() {
    let package = Package::new();
    package.file("Test.Main", "fonts/styled.woff2", "STYLED");
    package.file("Test.Main", "fonts/scripted.woff2", "SCRIPTED");
    package.file(
        "Test.Main",
        "main.css",
        "@font-face { font-family: A; src: url(fonts/styled.woff2) }",
    );
    package.file("Test.Main", "later.js", "/* later */");
    let files = library_files(&package.build().html);
    assert_eq!(files.keys().collect::<Vec<_>>(), ["Test.Main-1.2/later.js"]);

    package.file("Test.Main", "later.js", "add('@font-face { }')");
    let files = library_files(&package.build().html);
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        [
            "Test.Main-1.2/fonts/scripted.woff2",
            "Test.Main-1.2/later.js"
        ]
    );
    assert_eq!(
        files["Test.Main-1.2/fonts/scripted.woff2"],
        "data:font/woff2;base64,U0NSSVBURUQ="
    );
}

/// A worker has no access to the files in the page, so the speech engine of MathJax can't run
/// there. Its data would be more than half of the page.
#[test]
fn formulas_in_a_page_do_without_the_speech_engine() {
    let mut package = Package::new();
    package.h5p["preloadedDependencies"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "machineName": "H5P.MathDisplay", "majorVersion": 1, "minorVersion": 2 }));
    package.library("H5P.MathDisplay", json!({}));
    package.file("H5P.MathDisplay", "main.js", "/* math js */");
    package.file("H5P.MathDisplay", "main.css", "/* math css */");
    package.file("H5P.MathDisplay", "dist/mathjax.js", "/* mathjax */");

    // Versions without it get no settings.
    assert!(integration(&package.build().html)
        .get("libraryConfig")
        .is_none());

    for file in ["dist/sre/speech-worker.js", "dist/sre/mathmaps/en.json"] {
        package.file("H5P.MathDisplay", file, "{}");
        package.file("Test.Main", file, "{}");
    }
    let page = package.build();
    let options = json!({ "menuOptions": { "settings": { "enrich": false } } });
    assert_eq!(
        integration(&page.html)["libraryConfig"],
        json!({ "H5P.MathDisplay": { "renderer": { "mathjax": { "config": { "options": options } } } } })
    );
    assert_eq!(
        library_files(&page.html).keys().collect::<Vec<_>>(),
        [
            "H5P.MathDisplay-1.2/dist/mathjax.js",
            "Test.Main-1.2/dist/sre/mathmaps/en.json",
            "Test.Main-1.2/dist/sre/speech-worker.js",
        ]
    );
}

#[test]
fn later_stylesheets_bring_their_files_along() {
    let package = Package::new();
    package.file("Test.Main", "css/theme.css", "a{background:url(img/a.png)}");
    package.file("Test.Main", "css/img/a.png", "PNG");
    let found = library_files(&package.build().html);
    assert_eq!(found.len(), 1, "{found:?}");
    let css = "a{background:url(\"data:image/png;base64,UE5H\")}";
    let node = format!(
        "assert.strictEqual(Buffer.from('{}'.split(',')[1], 'base64').toString(), '{css}');",
        found["Test.Main-1.2/css/theme.css"].as_str().unwrap()
    );
    run_in_node("", &node);
}

#[test]
fn library_json_comes_only_with_a_script_that_reads_it() {
    let package = Package::new();
    assert!(library_files(&package.build().html).is_empty());
    package.file("Test.Main", "main.js", "load(folder + 'library.json')");
    let found = library_files(&package.build().html);
    assert_eq!(
        found.keys().collect::<Vec<_>>(),
        ["Test.Main-1.2/library.json"]
    );
}

#[cfg(unix)]
#[test]
fn links_in_a_library_are_skipped() {
    let package = Package::new();
    package.media("secret.png");
    let library = package.path("libraries/Test.Main-1.2");
    std::os::unix::fs::symlink(package.path("content/secret.png"), library.join("a.png")).unwrap();
    std::os::unix::fs::symlink(package.path("content"), library.join("folder")).unwrap();
    assert!(library_files(&package.build().html).is_empty());
}

#[test]
fn a_replaced_library_version_is_found_under_the_requested_name() {
    let mut package = Package::new();
    package.h5p["preloadedDependencies"][0]["minorVersion"] = json!(1);
    let bundle = package.build();
    assert_eq!(content_settings(&bundle)["library"], "Test.Main 1.2");
    assert_eq!(
        integration(&bundle.html)["libraryDirectories"],
        json!({ "Test.Main-1.1": "Test.Main-1.2" })
    );
}

#[test]
fn notices_name_file_version_author_and_licence() {
    let package = Package::new();
    package.library(
        "Test.Main",
        json!({ "author": "Ann <ann@host.test> */ x", "license": "MIT" }),
    );
    let html = package.build().html;
    for (file, code) in [("main.css", "/* main css */"), ("main.js", "/* main js */")] {
        let before = &html[..html.find(code).unwrap()];
        let notice = &before[before.rfind("/*!").unwrap()..];
        for part in [file, "Test.Main 1.2.3", "Ann <ann@host.test>", "MIT"] {
            assert!(notice.contains(part), "{part} in {notice}");
        }
        assert_eq!(notice.matches("*/").count(), 1, "{notice}");
    }
    let before = &html[..html.find("/* core js two */").unwrap()];
    let notice = &before[before.rfind("/*!").unwrap()..];
    for part in [
        "js/two.js",
        "H5P core",
        "Joubel",
        "contributors",
        "GPL version 3",
    ] {
        assert!(notice.contains(part), "{part} in {notice}");
    }

    package.library("Test.Main", json!({}));
    let html = package.build().html;
    assert!(html.contains("License: not stated"));
}

#[test]
fn license_texts_travel_with_the_page() {
    let package = Package::new();
    write(package.path("core/LICENSE.txt"), "GPL TEXT --> of core");
    write(package.path("core/fonts/some/OFL.txt"), "FONT TEXT");
    package.file("Test.Main", "LICENSE.md", "MAIN TEXT");
    package.file("Test.Main", "dist/app.js.LICENSE.txt", "BUILD TEXT");
    package.library("Test.Unused", json!({}));
    package.file("Test.Unused", "LICENSE", "UNUSED TEXT");
    for template in [TemplateKind::HtmlExternal, TemplateKind::Scorm12] {
        let html = package.build_with(&ExportOptions::default(), template).html;
        let after = &html[html.find("</html>").unwrap()..];
        assert_order(
            after,
            &[
                "<!--",
                "H5P core: LICENSE.txt",
                "GPL TEXT -- > of core",
                "H5P core: fonts/some/OFL.txt",
                "FONT TEXT",
                "Test.Main 1.2: LICENSE.md",
                "MAIN TEXT",
                "Test.Main 1.2: dist/app.js.LICENSE.txt",
                "BUILD TEXT",
                "-->",
            ],
        );
        assert!(!html.contains("UNUSED TEXT"));
    }
}

#[test]
fn comments_at_the_start_of_embedded_files_stay() {
    let package = Package::new();
    let notice = "/*! Some Lib v1 | (c) Somebody | MIT */";
    write(package.path("core/js/one.js"), notice);
    write(package.path("core/styles/one.css"), notice);
    package.file("Test.Main", "main.js", notice);
    package.file("Test.Main", "main.css", notice);
    assert_eq!(package.build().html.matches(notice).count(), 4);
}

#[test]
fn errors_name_what_is_missing() {
    let mut package = Package::new();
    package.h5p["mainLibrary"] = json!("");
    assert!(matches!(package.error(), ExportError::InvalidContent(_)));

    let mut package = Package::new();
    package.content = json!({ "sub": { "library": "Test.Gone 2.1", "params": {} } });
    match package.error() {
        ExportError::MissingLibraries(names) => assert!(names.contains("Test.Gone 2.1"), "{names}"),
        other => panic!("{other}"),
    }

    for listed in ["gone.js", "../Test.Main-1.2/main.js"] {
        let package = Package::new();
        package.library("Test.Main", json!({ "preloadedJs": [{ "path": listed }] }));
        match package.error() {
            ExportError::MissingAsset(name) => assert!(name.contains(listed), "{name}"),
            other => panic!("{other}"),
        }
    }

    let package = Package::new();
    fs::remove_file(package.path("core/styles/two.css")).unwrap();
    match package.error() {
        ExportError::MissingAsset(name) => assert!(name.contains("styles/two.css"), "{name}"),
        other => panic!("{other}"),
    }
}

/// Library styles must not make an exported page load anything from a font server.
#[test]
fn styles_load_no_fonts_from_other_servers() {
    let package = Package::new();
    package.library(
        "Test.Main",
        json!({ "preloadedJs": [], "preloadedCss": [{ "path": "main.css" }, { "path": "faces.css" }] }),
    );
    package.file(
        "Test.Main",
        "main.css",
        r#"/* @import url(https://kept.test/comment); */
@import url(https://fonts.test/a?family=One:wght@400;700);
@import url( "https://fonts.test/b" ) screen;
@IMPORT '//fonts.test/c;d' layer(x);
@import/**/url(http://fonts.test/e);
@import "sub/more.css";
.a{font-family:"One",sans-serif;content:"@import url(https://kept.test/text);"}
.b{background:url(https://kept.test/picture.png)}
@import url(https://fonts.test/unfinished)"#,
    );
    package.file(
        "Test.Main",
        "sub/more.css",
        "@import url(//fonts.test/nested);\n.more{color:red}",
    );
    package.file(
        "Test.Main",
        "faces.css",
        r#"@font-face{font-family:"Two";src:url(two.woff) format("woff"), url("https://fonts.test/two.woff2") format("woff2")}
@font-face {
  font-family: "Three";
  src: url(//fonts.test/three.eot);
  src: local("Three"), url(HTTPS://fonts.test/three.woff);
}
@font-face{font-family:Four;src:url(https://fonts.test/four.woff);font-weight:700}
.c{color:blue}"#,
    );
    package.file("Test.Main", "two.woff", "WOFF");
    package.file(
        "Test.Main",
        "later.css",
        "@import url(https://fonts.test/later);.d{top:0}",
    );
    let html = package.build().html;
    let later = library_files(&html);
    assert!(!html.to_lowercase().contains("fonts.test"), "{html}");
    for kept in [
        "/* @import url(https://kept.test/comment); */",
        "content:\"@import url(https://kept.test/text);\"",
        "background:url(https://kept.test/picture.png)",
        ".more{color:red}",
        "src:url(\"data:font/woff;base64,V09GRg==\") format(\"woff\")",
        "src: local(\"Three\")",
        "font-family:Four",
        "font-weight:700",
        ".c{color:blue}",
    ] {
        assert!(html.contains(kept), "{kept}\n{html}");
    }
    run_in_node(
        "",
        &format!(
            "assert.strictEqual(Buffer.from('{}'.split(',')[1], 'base64').toString(), '.d{{top:0}}');",
            later["Test.Main-1.2/later.css"].as_str().unwrap()
        ),
    );
}
