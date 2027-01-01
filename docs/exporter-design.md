# Native Rust Exporter Design (`crates/h5p-export`)

**Work Package:** `WP-30` (Design only — no exporter code written until owner accepts or adjusts this design)
**Reference implementation:** `h5p-export-cli` (read-only analysis + reference run on 4 Core 1.28 fixtures)
**Scope decision (`Q3`):** SCORM 1.2 + stand-alone HTML only (no SCORM 2004). Core 1.28 only (no Core 1.27 legacy mode).

Every factual statement in this document is marked with one of three provenance tags:
- **`[read from code]`** — verified directly in `h5p-export-cli` source, templates, `vendor/`, or installed `@lumieducation/h5p-html-exporter` / `simple-scorm-packager` code.
- **`[observed in reference output]`** — observed by running `h5p-export-cli --input <4 fixtures> --output <temp> --format both --core 1.28`.
- **`[assumed]`** — design assumption or recommendation not directly proven by the reference run.

---

## 1. Output Layouts and File Contents

Running `h5p-export-cli --format both --core 1.28` on all 4 fixtures (`TEST_M01_FillBlanks.h5p`, `TEST_M01_Guess_1.h5p`, `TEST_M01_Quiz.h5p`, `TEST_M01_SlideDeck.h5p`) succeeded with exit code 0 `[observed in reference output]`.

### 1.1 Per-Package Directory Structure

For package `<name>.h5p` `[read from code]` `[observed in reference output]`:

```text
<output>/<name>/
  HTML/
    index.html
    index/<media-subfolders>/...    (only created when the content has local media files)
  SCORM/
    <name>.zip
```

- `TEST_M01_FillBlanks`: `HTML/index.html`, `HTML/index/images/illustration-5SoubLHZ.png`, `SCORM/TEST_M01_FillBlanks.zip` `[observed in reference output]`.
- `TEST_M01_Guess_1`: `HTML/index.html`, `HTML/index/images/...`, `SCORM/TEST_M01_Guess_1.zip` `[observed in reference output]`.
- `TEST_M01_Quiz`: `HTML/index.html` (no `HTML/index/` folder because it has no local media), `SCORM/TEST_M01_Quiz.zip` `[observed in reference output]`.
- `TEST_M01_SlideDeck`: `HTML/index.html`, `HTML/index/audios/...`, `HTML/index/files/...`, `SCORM/TEST_M01_SlideDeck.zip` `[observed in reference output]`.

### 1.2 Stand-Alone HTML (`HTML/index.html` + `HTML/index/...`)

- `HTML/index.html` contains `[read from code]`:
  1. `<!doctype html><html class="h5p-iframe">` with UTF-8 charset and responsive `viewport` meta tag.
  2. Inline `<script>` defining `H5PIntegration` with `baseUrl: "."`, `url: "."`, `ajax: { setFinished: "", contentUserData: "" }`, `saveFreq: false`, `libraryUrl: ""`, and `contents["cid-<id>"]` whose `jsonContent` prefixes every local content media path with `index/` (e.g. `images/foo.png` → `index/images/foo.png`).
  3. Embed-mode URL query check (`?embed=true` hides the embed button; otherwise sets `embedCode` to an `<iframe>` pointing at the current page with `?embed=true`) `[read from code]`.
  4. Concatenated inline JS bundle (Core 1.28 scripts + library `preloadedJs` + `H5P.getPath` override + optional `furtherH5PInlineResources` & `loadFileOverrides.js`) `[read from code]`.
  5. Inline `<style>` containing the Core 1.28 styles + library `preloadedCss` with `url(...)` assets inlined as `data:` URIs `[read from code]`.
  6. Optional second `<style>` block with custom CSS (`--css`) followed by generated brand CSS (`--brandColor` / `--brandFont`) `[read from code]`.
  7. Wrapper `<div>` applying `margin: <marginY>px <marginX>px;` and (when `restrictWidthAndCenter` is on) `display: flex; justify-content: center;` around `<div style="max-width:<maxWidth>px;" class="h5p-content lag" data-content-id="<id>"></div>` `[read from code]`.
- `HTML/index/<relpath>` holds verbatim copies of the local content media files referenced in `content.json` `[read from code]` `[observed in reference output]`.

### 1.3 SCORM 1.2 Archive (`SCORM/<name>.zip`)

Observed entries in `TEST_M01_FillBlanks.zip` (11 entries, 2,053,631 bytes uncompressed) `[observed in reference output]`:

- `index.html` — self-contained player HTML with unprefixed media paths plus `<script src="SCORM_API_wrapper.js">` and `<script src="h5p-adaptor.js">` `[read from code]` `[observed in reference output]`.
- `SCORM_API_wrapper.js` — Pipwerks SCORM API discovery & LMS call wrapper `[read from code]` `[observed in reference output]`.
- `h5p-adaptor.js` — xAPI-to-SCORM bridge (`H5P.externalDispatcher.on('xAPI', ...)`, filters out `h5p-subContentId` sub-events, writes score/status/session_time, prevents status/score downgrade) `[read from code]` `[observed in reference output]`.
- `imsmanifest.xml` — SCORM 1.2 manifest (`<organizations>`, `<item>` with `<metadata>` before `<adlcp:masteryscore>`, `<resource adlcp:scormtype="sco" href="index.html">` listing all root files and media) `[read from code]` `[observed in reference output]`.
- `metadata.xml` — IMS LOM metadata file referenced by `<adlcp:location>metadata.xml</adlcp:location>` `[observed in reference output]`.
- `adlcp_rootv1p2.xsd`, `ims_xml.xsd`, `imscp_rootv1p1p2.xsd`, `imsmd_rootv1p2p1.xsd` — SCORM 1.2 XML Schema definitions `[observed in reference output]`.
- `images/...`, `audios/...`, `files/...` — local content media files at archive root `[read from code]` `[observed in reference output]`.

Note on `imsmanifest.xml` validity `[read from code]`: `simple-scorm-packager 0.2.7` emitted invalid XML ordering (`<metadata>` after `<adlcp:masteryscore>`, `<metadata>` directly under `<resources>`, and non-`xs:ID` organization identifiers), requiring `fixScormManifest`. Generating `imsmanifest.xml` directly in Rust avoids this defect by emitting schema-valid XML directly `[assumed]`.

---

## 2. How Core 1.28 Scripts, Styles, Fonts, and Extra Library Assets Enter `index.html`

### 2.1 Scripts
- Core scripts come from Core 1.28 `player_core_scripts` (already listed in `assets/h5p/core-1.28.toml`) followed by topologically ordered library `preloadedJs` files `[read from code]`.
- Each file is prefixed with a `/*!@license <path> by <author> licensed under <license>*/` comment and every `</script>` sequence inside script text is escaped as `<\/script>` `[read from code]`.
- Appended to the script bundle `[read from code]`:
  1. `H5P.getPath` override so `data:` URIs and relative paths work without a server host prefix.
  2. If any non-editor runtime library files were not already inlined (excluding `language/`, `semantics.json`, `icon.svg`, `upgrades.js`, `presave.js`, and `library.json` except `H5P.Timeline-*`, keeping `.js`/`.css`/`.json`/audio/video/image files without `"font"` in the path): a `var furtherH5PInlineResources = { "<Lib-X.Y>/<file>": "data:<mime>;base64,..." };` map plus `loadFileOverrides.js` overriding `H5P.ContentType.prototype.getLibraryFilePath`, `HTMLScriptElement.prototype.setAttribute`, `HTMLLinkElement.prototype.setAttribute`, and `fetch` `[read from code]`.
- **Our page builder** (`crates/h5p-export`: `bundle.rs`, `inline.rs`, `later_files.rs`, `assets/export_page.js`) works from a functional description of what H5P core, the libraries and an LMS need (December 2026), not from the steps above:
  - Every script and stylesheet has its own element, with a comment that names file, source, author and license. An unfinished statement or comment in one file can't affect the next.
  - `later_files.rs` picks the library files a script may ask for while the content runs. It leaves out what only the editor, a build or a reader of the documentation uses, and fonts and pictures that a stylesheet already brings along. Unknown files count as needed. If a script writes `@font-face` rules itself (MathJax in H5P.MathDisplay), the other fonts come along too, and `library_files.js` puts them into these rules.
  - `formulas.rs` switches off speech and braille for formulas: MathJax 4 makes them in a web worker, which can't read the files in the page.
  - `export_page.js` holds what depends on the address the page is open at: `H5P.getPath`, the embed code and `?embed=true`.
- In Rust (`crates/h5p-export`), we do **not** need `uglify-js` — embedding the already-minified Core 1.28 & library scripts as they are (with `</script` escaped) avoids an external JS minifier dependency and eliminates JS parse-error risks `[assumed]`.

### 2.2 Styles and Core 1.28 CSS Nesting Preservation
- Core 1.28 styles are loaded in `H5PCore::$styles` order `[read from code]`:
  `h5p-fonts.css`, `h5p.css`, `h5p-confirmation-dialog.css`, `h5p-core-button.css`, `h5p-theme.css`, `h5p-theme-variables.css`, `h5p-tooltip.css`, `h5p-table.css`, followed by topologically ordered library `preloadedCss`.
- `@import` rules inside stylesheets are recursively resolved relative to the importing stylesheet `[read from code]`.
- Relative `url(...)` references (fonts, icons, SVGs, PNGs) are resolved relative to the stylesheet's folder and rewritten inline as `data:<mime>;base64,...` URIs; redundant legacy font URLs (`.eot`, `.ttf`, `.svg`) in `@font-face` rules can be dropped when `.woff`/`.woff2` is present `[read from code]`.
- **Why CSS nesting broke in Lumi and how Rust preserves it:**
  - `clean-css 4` (`postcss-clean`) does not understand CSS nesting (used heavily by `H5P.Components` and `h5p-theme.css`) and drops every rule following a nested block `[read from code]`.
  - `h5p-export-cli` works around this for `--core 1.28` by monkey-patching `postcss-clean` with `compactCss()`, which only strips non-`/*!` comments and whitespace without rewriting selectors or values `[read from code]`.
  - In Rust, our CSS bundler will resolve `@import` and rewrite `url(...)` to `data:` URIs on raw CSS text (or preserve nested syntax untouched with a simple comment/whitespace stripper that never parses/drops nested rules, `@layer`, or `@container`) `[assumed]`.

---

## 3. SCORM Wrapper and xAPI-to-SCORM Adaptor Provenance & Licenses

| Asset | Origin | License | Reuse Assessment |
|---|---|---|---|
| `SCORM_API_wrapper.js` (`v1.1.20180906`) | Philip Hutchison (`pipwerks/scorm-api-wrapper`), vendored in `h5p-export-cli/vendor/scorm-client/` `[read from code]` | **MIT-style license** (`http://pipwerks.mit-license.org/`) `[read from code]` | **Directly reusable** as a vendored static file inside `crates/h5p-export/assets/` with its original copyright header preserved `[assumed]`. |
| `h5p-adaptor.js` | Vendored in `h5p-export-cli/vendor/scorm-client/` (package license `MIT`; README notes it came from the Lumi fork and was extended with session time, mastery score, non-downgrade, `pagehide`, and `subContentId` filtering) `[read from code]` | `h5p-export-cli` is `MIT`, while upstream Lumi Desktop is `GPL-3.0`/`AGPL-3.0` `[read from code]` | Not used. `crates/h5p-export/assets/scorm12/h5p-adaptor.js` was written in December 2026 from a description of the behavior an LMS sees (SCORM 1.2 only: score, status, mastery score, session time, end of the session). It replaces an earlier script (up to v0.3.7) that followed the vendored one. |
| SCORM 1.2 XSD files (`adlcp_rootv1p2.xsd`, `ims_xml.xsd`, `imscp_rootv1p1p2.xsd`, `imsmd_rootv1p2p1.xsd`) | Standard IMS Global / ADL SCORM 1.2 XML Schemas shipped by `simple-scorm-packager` (`MIT`) `[read from code]` | Not stated in the files; `imscp_rootv1p1p2.xsd` has a copyright note of IMS Global `[read from code]` | **Reusable** (~43 KB total) so LMS validators and `xmllint` tests can validate `imsmanifest.xml` offline `[assumed]`. |
| `loadFileOverrides.js` | `@lumieducation/h5p-html-exporter` (`GPL-3.0-or-later`) `[read from code]` | GPL-3.0-or-later (`package.json` and `LICENSE` of the package) `[read from code]` | Not used. `crates/h5p-export/assets/library_files.js` does this job. It was written in December 2026 from a functional description of what H5P core and the libraries need, and replaces an earlier script (up to v0.3.7) that was written after reading this file. |

---

## 4. Export Options: Carry Over Now vs Defer

### Carry Over in v1 (`WP-31`–`WP-34`) `[read from code]` `[assumed]`
- `format`: `scorm` (SCORM 1.2 ZIP), `html` (stand-alone HTML + external `index/` media), or `both` `[read from code]`.
- `mastery_score` (`u8`, 0..=100, default `75`, preserving `0`) `[read from code]`.
- `max_width` (`Option<u32>`, default `Some(1200)`) and `restrict_width_and_center` (default `true`) `[read from code]`.
- `margin_x` (default `0`), `margin_y` (default `20`) `[read from code]`.
- `extra_css` (`Option<String>` — loaded from file path or pasted in Export dialog) `[read from code]`.
- `language` (`String`, default `"en"`, using `h5p-core`'s EN/DE/FR/ES `default_client_l10n`) `[read from code]` `[assumed]`.
- `brand_color` (`Option<String>`, `#rgb` or `#rrggbb`) and `brand_font` (`Option<String>`, CSS `font-family` or `"inherit"`, generating the 16 WCAG-contrast-checked `--h5p-theme-*` CSS variables from `src/brand.ts` placed after `extra_css`) `[read from code]`.
- `show_rights` (default `false`), `show_embed` (default `false` in HTML export) `[read from code]`.

### Can Wait (Post-v1 / CLI Batch Mode) `[read from code]` `[assumed]`
- `--masteryFile` per-package JSON map (batch CLI feature) `[read from code]`.
- `--report <file>` JSON batch report `[read from code]`.
- `--core 1.27` toggle (H5P Studio is Core 1.28 only per `Q1` and owner decision) `[read from code]`.
- `--workDir` / `--keepWork` / `--libraryDir` overrides (H5P Studio already has its workspace & v128 + user library layers) `[assumed]`.
- Single-file base64-inlined HTML (`createSingleBundle`) where even videos/images are base64-encoded inside `index.html` — easy to add later if needed, not default because large media bloats HTML `[read from code]` `[assumed]`.

---

## 5. Comparison Strategy Against Reference Output

We will **not** assert byte-for-byte equality with `h5p-export-cli` (differences are expected due to script minification, random content IDs, timestamps, and metadata sizes) `[read from code]` `[assumed]`. Instead, automated comparison tests will verify `[assumed]`:

1. **File lists:** For each of the 4 fixtures, the set of relative paths inside `SCORM/<name>.zip` and under `HTML/` matches the reference output (same media files, `index.html`, `imsmanifest.xml`, `metadata.xml`, 4 `.xsd` files, `SCORM_API_wrapper.js`, `h5p-adaptor.js`).
2. **`imsmanifest.xml` structure & XSD validity:**
   - Valid XML parsing cleanly; `<manifest>` declares SCORM 1.2 schema & namespaces; `<organization>` and `<item>` identifiers are valid `xs:ID`; `<metadata>` precedes `<adlcp:masteryscore>`; `<adlcp:masteryscore>` matches requested score (including `0`); `<resource>` lists every non-manifest, non-XSD, non-metadata file present in the ZIP and no missing paths `[read from code]` `[assumed]`.
   - When `xmllint` is installed locally, `tests/scorm_schemas.rs` validates `imsmanifest.xml` and `metadata.xml` against the bundled `.xsd` schemas.
   - `metadata.xml` names the author with the role `Author`; a language that is no valid tag is written as `x-none`.
3. **HTML & CSS integrity:**
   - Stylesheets and fonts on other servers (`@import`, `src` in `@font-face`) are left out (`remote_fonts.rs`), so a page contacts no font server. Pictures on servers and addresses in the content stay.
   - `index.html` parses with valid `H5PIntegration` JSON (`contents["cid-..."].jsonContent` parses as JSON and all local media paths exist on disk/in ZIP) `[assumed]`.
   - Core 1.28 nested CSS selectors (e.g. `.h5p-theme-button` rules following nested blocks in `H5P.Components` / `h5p-theme.css`) survive intact in `<style>` `[read from code]` `[assumed]`.
   - Zero unresolved relative `url(...)` references to local `.woff`/`.woff2`/`.svg`/`.png` font or theme assets `[assumed]`.
4. **SCORM 1.2 runtime behavior:** Unit test `h5p-scorm12-adaptor.js` + `SCORM_API_wrapper.js` against a mock `window.API` (via `node --test` if Node is available) verifying `LMSInitialize`, mastery pass/fail/incomplete, no downgrade on re-launch, `subContentId` filtering, `cmi.core.session_time` formatting, and `pagehide` finish `[read from code]` `[assumed]`.

---

## 6. Unknowns / Open Items Found During Investigation

1. **Content file scanning depth:** `h5p-html-exporter` uses `ContentFileScanner` driven by each library's `semantics.json` (`image`, `video`, `audio`, `file` field types), whereas `h5p-core` currently walks `content.json` strings (`select_content_files_to_keep`) `[read from code]`. For HTML export path prefixing (`images/a.png` → `index/images/a.png`), we must verify whether any content type stores media paths inside HTML strings (`<img src="images/...">`) or only in `{ "path": "..." }` objects; `h5p-html-exporter` only rewrites `ref.context.params.path` on `{ "path": ... }` objects `[read from code]` `[assumed]`.
2. **Real LMS testing:** `imsmanifest.xml` validity against the 4 XSDs is necessary, and Moodle / ILIAS / SCORM Cloud import behavior on Rust-generated ZIPs cannot be verified until a human uploads an exported ZIP into a live LMS `[assumed]`.
3. **`H5P.Timeline-*` / dynamic library loaders:** `HtmlExporter.js` includes special-case handling for `H5P.Timeline-*` (`library.json`) and `furtherH5PInlineResources` (`loadFileOverrides.js`) for libraries that load extra assets dynamically at runtime `[read from code]`. None of our 4 local fixtures use `H5P.Timeline` or `H5P.BranchingScenario`, so that code path will be verified with a synthetic test fixture `[assumed]`.

---

## 7. Proposed Split: `WP-31` to `WP-34`

### WP-31 — `crates/h5p-export` Core HTML Bundler & Nesting-Safe CSS Inliner
- **Goal:** Create `crates/h5p-export` workspace crate that turns an `h5p-core` session (or `.h5p` file) into a working stand-alone HTML folder (`index.html` + `index/<media>`).
- **Steps:**
  1. Add `crates/h5p-export` to root `Cargo.toml` depending on `h5p-core`, `base64`, `mime_guess`, `zip`, `serde`, `serde_json`.
  2. Implement script bundler (Core 1.28 `player_core_scripts` + topologically ordered `preloadedJs`, a notice before each file, `</script` escaping, map of the remaining library files + `library_files.js`, `export_page.js`).
  3. Implement nesting-safe CSS bundler (Core 1.28 `core_styles` + `preloadedCss`, recursive `@import`, `url(...)` → base64 `data:` URI rewriting with redundant legacy font removal, zero stripping of CSS nesting).
  4. Implement `brand.rs` (porting WCAG contrast & `--h5p-theme-*` variable generation from `src/brand.ts`) and `ExportOptions`.
  5. Implement `export_html_external(...)` writing `index.html` + `index/<media>` cleanly.
- **Done when:** Offline synthetic tests pass (nesting preserved, `url()` inlined, `brand_color` contrast >= 4.5, media copied with `index/` prefix) and ignored fixture test exports all 4 fixtures with matching file lists vs reference.

### WP-32 — SCORM 1.2 Packager, Manifest Generator & SCORM Client Adaptor
- **Goal:** Generate XSD-valid SCORM 1.2 `.zip` packages from `crates/h5p-export` with zero Node dependencies.
- **Steps:**
  1. Vendor `SCORM_API_wrapper.js` (MIT) and the 4 SCORM 1.2 `.xsd` files into `crates/h5p-export/assets/scorm12/`.
  2. Write our own `h5p-adaptor.js` (SCORM 1.2 only: `LMSInitialize`, `cmi.core.score.*`, `cmi.student_data.mastery_score`, no score/status downgrade, `subContentId` filter, `cmi.core.session_time`, `pagehide` commit+finish).
  3. Implement the manifest writer (`scorm.rs`; its structure follows `simple-scorm-packager`, see `THIRD_PARTY_NOTICES.md`) generating schema-valid `imsmanifest.xml` (proper element order, `xs:ID` sanitization, XML escaping, `adlcp:masteryscore`, all files listed) and `metadata.xml`.
  4. Implement `export_scorm12(...)` writing the SCORM 1.2 ZIP atomically (`tmp -> fsync -> rename`).
- **Done when:** Offline tests verify manifest structure, `xs:ID` escaping, `mastery_score == 0`, file-list completeness, and (when `xmllint` is present) XSD validation against the bundled schemas; JS adaptor unit test passes against a mock SCORM 1.2 `window.API`.

### WP-33 — Desktop Export Dialog & `File > Export` Integration
- **Goal:** Expose Stand-Alone HTML and SCORM 1.2 export directly in H5P Studio.
- **Steps:**
  1. Add `File > Export to SCORM 1.2…` and `File > Export to Standalone HTML…` menu items in `crates/app-tauri/src/menu.rs` + a lightweight modal Export dialog in `ui/` (mastery score, max width, margins, language, brand color/font, optional custom CSS file).
  2. Add async Tauri commands (`export_scorm_dialog`, `export_html_dialog`) running `crates/h5p-export` in `spawn_blocking` after capturing current editor state via `requestEditorContent(true)`.
  3. Persist last-used export options in `settings.json` and display export timing & status in the status bar.
- **Done when:** `cargo clippy --workspace --all-targets -- -D warnings`, `ui build`, and workspace tests pass; manual test exports a fixture from the `.app` into both SCORM 1.2 ZIP and HTML and opens cleanly in Safari.

### WP-34 — Golden Fixture Comparison Suite & Optional Native Batch CLI
- **Goal:** Automated structural comparison tests against all 4 real fixtures (+ optional native Rust batch CLI if wanted by owner).
- **Steps:**
  1. Add an `#[ignore]` integration test suite in `crates/h5p-export/tests/real_fixtures.rs` exporting all 4 local fixtures to both HTML and SCORM 1.2 and verifying file lists, `imsmanifest.xml` structure/XSD validity, nested CSS preservation, and zero broken media references.
  2. (Optional, pending owner confirmation) Add a thin Rust CLI binary in `crates/h5p-export` for batch folder export compatible with `--input`/`--output`/`--format`/`--masteryScore`/`--brandColor`.
- **Done when:** All 4 fixtures pass automated structural + XSD validation in `cargo test -p h5p-export -- --include-ignored`, and owner validates an exported SCORM 1.2 ZIP in an LMS (e.g. Moodle / SCORM Cloud).


