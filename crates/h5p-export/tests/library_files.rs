//! `assets/library_files.js`: libraries in an exported page find the embedded files at run time.
use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager};
use h5p_export::{export_session_html, ExportOptions};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SCRIPT: &str = include_str!("../assets/library_files.js");

/// Small stand-ins for the browser and H5P core. They record which address reaches the browser.
const BROWSER: &str = r#"
const assert = require('assert');
const fs = require('fs');
const vm = require('vm');

const PIC = 'data:image/svg+xml;base64,UElD';
const JSON_FILE = 'data:application/json;base64,e30=';
const files = {
  'T.Lib-1.2/assets/pic.svg': PIC,
  'T.Lib-1.2/my pic \u00e4.svg': PIC,
  'T.Lib-1.2/100% #1.svg': PIC,
  'T.Lib-1.2/library.json': JSON_FILE,
};
const DIR = './libraries/T.Lib-1.2';

function page({ map = files, h5p = true, extra = {}, baseURI = 'https://host.test/a%20b/index.html?embed=true#x' } = {}) {
  class Element {
    constructor() { this.attributes = {}; }
    setAttribute(name, value) {
      if (arguments.length < 2) throw new TypeError('2 arguments required');
      this.attributes[String(name).toLowerCase()] = value;
    }
  }
  const element = (property) => {
    const type = class extends Element {};
    Object.defineProperty(type.prototype, property, {
      configurable: true, enumerable: true,
      get() { return this.attributes[property]; },
      set(value) { this.attributes[property] = value; },
    });
    return type;
  };
  const HTMLMediaElement = element('src');
  class Request {
    constructor(input, init = {}) {
      if (init.used) throw new TypeError('body already used');
      this.url = input.url || new URL(input, baseURI).href;
      this.method = init.method || 'GET';
    }
  }
  class XMLHttpRequest { open(...args) { this.opened = args; } }
  const box = {
    URL, Element, HTMLMediaElement, Request, XMLHttpRequest, fetched: [],
    HTMLImageElement: element('src'), HTMLSourceElement: element('src'),
    HTMLScriptElement: element('src'), HTMLLinkElement: element('href'), HTMLAnchorElement: element('href'),
    Audio: class extends HTMLMediaElement { constructor(src) { super(); if (src !== undefined) this.attributes.src = src; } },
    fetch(...args) { box.fetched.push(args); return Promise.resolve('response'); },
    document: { baseURI }, ...extra,
  };
  if (map) box.h5pStudioLibraryFiles = map;
  if (h5p) {
    box.H5PIntegration = { url: '.' };
    box.H5P = {
      getLibraryPath: (library) => box.H5PIntegration.url + '/libraries/' + library,
      ContentType: function (root) {
        function ContentType() {}
        ContentType.prototype.isRoot = () => root;
        ContentType.prototype.getLibraryFilePath = function (file) {
          return box.H5P.getLibraryPath(this.libraryInfo.versionedNameNoSpaces) + '/' + file;
        };
        return ContentType;
      },
    };
  }
  box.window = box;
  const before = Object.keys(box);
  vm.runInContext(fs.readFileSync(process.argv[2], 'utf8'), vm.createContext(box));
  assert.deepStrictEqual(Object.keys(box), before, 'new globals');
  return box;
}

function src(box, value) {
  const image = new box.HTMLImageElement();
  image.src = value;
  const other = new box.HTMLImageElement();
  other.setAttribute('SRC', value);
  assert.strictEqual(other.src, image.src, 'property and setAttribute differ');
  return image.src;
}
"#;

/// Runs `cases` after the stand-ins. Everything goes through files: Windows limits the command line.
fn run_in_node(cases: &str) {
    let node = Command::new("node").arg("--version").output();
    if !node.is_ok_and(|out| out.status.success()) {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let test = tmp.path().join("test.cjs");
    let script = tmp.path().join("library_files.js");
    fs::write(&script, SCRIPT).unwrap();
    fs::write(
        &test,
        format!("{BROWSER}\n(async () => {{\n{cases}\n}})().catch((e) => {{ console.error(e); process.exit(1); }});\n"),
    )
    .unwrap();
    let out = Command::new("node")
        .arg(&test)
        .arg(&script)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "library_files.js: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn exact_file_is_the_data_url_and_folders_stay_core_addresses() {
    run_in_node(
        r#"
const box = page();
const type = box.H5P.ContentType(true);
const instance = new type();
instance.libraryInfo = { versionedNameNoSpaces: 'T.Lib-1.2' };
assert.strictEqual(instance.getLibraryFilePath('assets/pic.svg'), PIC);
assert.strictEqual(instance.getLibraryFilePath('100% #1.svg'), PIC);
for (const file of ['', 'assets', 'none.svg', 'constructor', '__proto__']) {
  assert.strictEqual(instance.getLibraryFilePath(file), DIR + '/' + file);
}
assert.strictEqual(instance.isRoot(), true);
"#,
    );
}

#[test]
fn every_spelling_of_an_embedded_address_matches() {
    run_in_node(
        r#"
const spellings = [
  DIR + '/assets/pic.svg', DIR + '//assets/pic.svg', DIR + '/assets/pic.svg?v=1#x', 'libraries/T.Lib-1.2/assets/pic.svg',
  DIR + '/my pic \u00e4.svg', DIR + '/my%20pic%20%C3%A4.svg', DIR + '/100% #1.svg', DIR + '/100%25%20%231.svg', PIC + '?_=1',
];
for (const baseURI of ['https://host.test/a%20b/index.html?embed=true#x', 'file:///C:/a%20b/index.html', 'blob:null/1', 'about:blank']) {
  const box = page({ baseURI });
  for (const value of spellings) assert.strictEqual(src(box, value), PIC, baseURI + ' ' + value);
}
assert.strictEqual(src(page(), 'https://host.test/a%20b/libraries/T.Lib-1.2/assets/pic.svg'), PIC);
assert.strictEqual(src(page({ baseURI: 'file:///C:/a%20b/index.html' }), 'file:///C:/a%20b/libraries/T.Lib-1.2/assets/pic.svg'), PIC);
"#,
    );
}

#[test]
fn other_values_reach_the_browser_unchanged() {
    run_in_node(
        r#"
const box = page();
const values = [
  'https://www.youtube.com/iframe_api', 'https://other.test/a%20b/libraries/T.Lib-1.2/assets/pic.svg',
  'http://host.test/a%20b/libraries/T.Lib-1.2/assets/pic.svg', 'https://host.test/libraries/T.Lib-1.2/assets/pic.svg',
  DIR + '/none.svg', DIR + '/constructor', DIR + '/%E0%A4%A.svg', './libraries/__proto__', 'constructor', './libraries/',
  'content/pic.svg', '', 'data:image/gif;base64,R0lG?x', 'blob:null/1', 'https://', null, undefined, 7,
  Symbol('s'), Object.create(null), { toString() { throw new Error('own'); } },
];
for (const value of values) assert.strictEqual(src(box, value), value);

const image = new box.HTMLImageElement();
image.setAttribute('alt', DIR + '/assets/pic.svg');
assert.strictEqual(image.attributes.alt, DIR + '/assets/pic.svg');
assert.throws(() => image.setAttribute('src'), TypeError);
const anchor = new box.HTMLAnchorElement();
anchor.href = DIR + '/library.json';
assert.strictEqual(anchor.href, DIR + '/library.json');
anchor.setAttribute('href', DIR + '/library.json');
assert.strictEqual(anchor.href, DIR + '/library.json');
"#,
    );
}

#[test]
fn elements_and_requests_get_the_embedded_file() {
    run_in_node(
        r#"
const box = page();
const elements = [['HTMLMediaElement', 'src'], ['HTMLSourceElement', 'src'], ['HTMLScriptElement', 'src'], ['HTMLLinkElement', 'href']];
for (const [type, name] of elements) {
  const one = new box[type]();
  one[name] = DIR + '/assets/pic.svg';
  assert.strictEqual(one[name], PIC, type);
  const two = new box[type]();
  two.setAttribute(name, DIR + '/assets/pic.svg');
  assert.strictEqual(two[name], PIC, type);
}
assert.strictEqual(new box.Audio(DIR + '/assets/pic.svg').src, PIC);
assert.strictEqual(new box.Audio().src, undefined);

const xhr = new box.XMLHttpRequest();
xhr.open('GET', DIR + '/library.json', false, 'user', 'password');
assert.deepStrictEqual(xhr.opened, ['GET', JSON_FILE, false, 'user', 'password']);
xhr.open('GET', new URL('https://host.test/a%20b/libraries/T.Lib-1.2/library.json'));
assert.deepStrictEqual(xhr.opened, ['GET', JSON_FILE]);
xhr.open('GET');
assert.deepStrictEqual(xhr.opened, ['GET']);

const options = { method: 'GET' };
assert.strictEqual(await box.fetch(DIR + '/library.json', options), 'response');
assert.strictEqual(box.fetched[0][0], JSON_FILE);
assert.strictEqual(box.fetched[0][1], options);
await box.fetch(new box.Request(DIR + '/library.json', { method: 'HEAD' }), options);
assert.strictEqual(box.fetched[1][0].url, JSON_FILE);
assert.strictEqual(box.fetched[1][0].method, 'HEAD');
assert.strictEqual(box.fetched[1][1], options);
const own = new box.Request('content/a.json');
await box.fetch(own);
assert.strictEqual(box.fetched[2][0], own);
await box.fetch();
assert.strictEqual(box.fetched[3].length, 0);
const used = new box.Request(DIR + '/library.json');
used.used = true;
await assert.rejects(box.fetch(used), TypeError);
"#,
    );
}

/// MathJax writes the rules for its fonts while it runs: most of them one by one into a stylesheet
/// that is open already, the first ones as the text of a new `style` element.
#[test]
fn font_rules_written_by_a_script_get_the_embedded_font() {
    run_in_node(
        r#"
const FONT = 'data:font/woff2;base64,Rk9OVA==';
const FOLDER = 'https://host.test/a%20b/libraries/T.Lib-1.2/fonts/';
const rule = (address) => `@font-face { font-family: A; src: url("${address}") format("woff2"); }`;
class CSSFontFaceRule { constructor(text) { this.cssText = text; } }
class CSSStyleRule { constructor(text) { this.cssText = text; } }
class CSSStyleSheet {
  constructor(rules = []) { this.cssRules = []; rules.forEach((text, i) => this.insertRule(text, i)); }
  insertRule(text, index = 0) {
    this.cssRules.splice(index, 0, new (text.startsWith('@font-face') ? CSSFontFaceRule : CSSStyleRule)(text));
    return index;
  }
  deleteRule(index) { this.cssRules.splice(index, 1); }
}
class HTMLStyleElement { constructor(...rules) { this.sheet = new CSSStyleSheet(rules); } }
const observers = [];
class MutationObserver {
  constructor(callback) { this.callback = callback; }
  observe(target, options) { this.target = target; this.options = options; observers.push(this); }
}
const extra = { CSSFontFaceRule, CSSStyleRule, CSSStyleSheet, HTMLStyleElement, MutationObserver };
const style = new HTMLStyleElement('.a { color: red; }', rule(FOLDER + 'a.woff2'), rule(FOLDER + 'other.woff2'), '.b { }');
const box = page({ map: { ...files, 'T.Lib-1.2/fonts/a.woff2': FONT }, extra });

const sheet = new CSSStyleSheet();
assert.strictEqual(sheet.insertRule(rule(FOLDER + 'a.woff2'), 0), 0);
assert.strictEqual(sheet.cssRules[0].cssText, rule(FONT));
sheet.insertRule(`@font-face { src: url(${DIR}/fonts/a.woff2) }`, 0);
assert.strictEqual(sheet.cssRules[0].cssText, `@font-face { src: url("${FONT}") }`);
sheet.insertRule(`.c { background: url('${DIR}/assets/pic.svg') }`, 0);
assert.strictEqual(sheet.cssRules[0].cssText, `.c { background: url("${PIC}") }`);
for (const text of ['.d { color: url_like; }', rule('https://other.test/a.woff2'), rule(FONT)]) {
  sheet.insertRule(text);
  assert.strictEqual(sheet.cssRules[0].cssText, text);
}

assert.strictEqual(observers.length, 1);
assert.strictEqual(observers[0].target, box.document);
assert.ok(observers[0].options.childList && observers[0].options.subtree);
const plain = style.sheet.cssRules[0];
observers[0].callback([{ addedNodes: [{}, style, { sheet: null }] }]);
assert.deepStrictEqual(style.sheet.cssRules.map((r) => r.cssText),
  ['.a { color: red; }', rule(FONT), rule(FOLDER + 'other.woff2'), '.b { }']);
assert.strictEqual(style.sheet.cssRules[0], plain);

page({ extra });
assert.strictEqual(observers.length, 1, 'a page without embedded fonts is left alone');
"#,
    );
}

#[test]
fn does_nothing_without_the_map_or_without_h5p() {
    run_in_node(
        r#"
for (const options of [{ map: null }, { h5p: false }, { map: null, h5p: false }]) {
  assert.strictEqual(src(page(options), DIR + '/assets/pic.svg'), DIR + '/assets/pic.svg');
}
"#,
    );
}

#[test]
fn script_can_stand_inside_a_script_element() {
    let lower = SCRIPT.to_ascii_lowercase();
    assert!(!lower.contains("</script"));
    assert!(!lower.contains("<!--"));
}

fn write(path: PathBuf, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Exports a content whose only library has a preloaded script and the given extra file.
fn export_with_file(tmp: &Path, extra: Option<&str>) -> String {
    let manifest = CoreAssetManifest::embedded_v128().unwrap();
    for rel in manifest
        .player_core_scripts
        .iter()
        .chain(&manifest.core_styles)
    {
        write(tmp.join("core").join(rel), "/* stub */");
    }
    let lib = tmp.join("user/Test.Sound-1.0");
    write(
        lib.join("library.json"),
        r#"{"title":"Sound","machineName":"Test.Sound","majorVersion":1,"minorVersion":0,
            "patchVersion":0,"runnable":1,"preloadedJs":[{"path":"a.js"}]}"#,
    );
    write(lib.join("semantics.json"), "[]");
    write(lib.join("a.js"), "/* preloaded */");
    if let Some(file) = extra {
        write(lib.join(file), "SOUND");
    }
    fs::create_dir_all(tmp.join("editor")).unwrap();
    fs::create_dir_all(tmp.join("libraries")).unwrap();
    let paths = H5pAssetPaths {
        core_dir: tmp.join("core"),
        editor_dir: tmp.join("editor"),
        classic_libraries_dir: tmp.join("libraries"),
        v128_libraries_dir: None,
        user_libraries_dir: Some(tmp.join("user")),
        mathjax_dir: None,
    };
    let ws = WorkspaceManager::new(paths, manifest).unwrap();
    let doc = ws.create_new(LibrarySet::V128).unwrap();
    ws.apply_editor_state(
        &doc.session_id,
        SavePayload {
            main_library: "Test.Sound 1.0".into(),
            params: json!({}),
            metadata: json!({ "title": "Sound" }),
        },
    )
    .unwrap();
    let out = tmp.join("out");
    export_session_html(&ws, &doc.session_id, &out, &ExportOptions::default()).unwrap();
    fs::read_to_string(out.join("index.html")).unwrap()
}

#[test]
fn exported_page_holds_the_map_and_then_the_script() {
    let tmp = tempfile::tempdir().unwrap();
    let html = export_with_file(tmp.path(), Some("sounds/ok.mp3"));
    let library = html.find("/* preloaded */").unwrap();
    let map = html
        .find(r#"var h5pStudioLibraryFiles={"Test.Sound-1.0/sounds/ok.mp3":"data:audio/mpeg;base64,U09VTkQ="};"#)
        .expect("map of embedded files");
    assert!(!SCRIPT.trim().is_empty());
    let script = html.find(SCRIPT.trim()).expect("library_files.js");
    let body = html.find("<body>").unwrap();
    assert!(library < map && map < script && script < body);
}

#[test]
fn exported_page_without_extra_files_has_no_map() {
    let tmp = tempfile::tempdir().unwrap();
    let html = export_with_file(tmp.path(), None);
    assert!(!html.contains("h5pStudioLibraryFiles"));
}
