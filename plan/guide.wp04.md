
### WP-04 Automated protocol smoke tests

**Goal:** know, without opening the app, that every URL the server hands to H5P can be fetched, and that a save keeps the content, for every fixture and both library sets.

**Background:** the fixtures are `H5P.GuessTheAnswer 1.5`, `H5P.Blanks 1.14`, `H5P.QuestionSet 1.20` and `H5P.SlideDeck 1.0`. The current test only checks that a few strings occur in the pages.

**Steps**

1. Add `crates/h5p-core/tests/smoke_real_packages.rs`. All tests in it are `#[ignore]` (they need real assets, see WP-02).
2. Call the router directly instead of opening a socket: `h5p_core::server::build_router(ws)` with `tower::ServiceExt::oneshot`, and read bodies with `axum::body::to_bytes`. No new dependency is needed.
3. For each fixture and for `LibrarySet::V128` and `LibrarySet::Classic`:
   1. open the package;
   2. get `/view/player/{sid}`; collect every URL from the `<link>` and `<script>` tags and from `H5PIntegration` (`core.styles`, `core.scripts`, and `styles` and `scripts` of the content); request each one and expect status 200;
   3. get `/view/editor/{sid}`; do the same for the tags and for `H5PIntegration.editor.assets`;
   4. get `/h5p/ajax/{sid}?action=content-type-cache` and check that the main library is listed;
   5. get `action=libraries` for the main library; expect 200; request every URL in `javascript` and `css`;
   6. save to a temp folder with the unchanged content, re-open, and compare: `content.json` as JSON values, the list of files under `content/`, `mainLibrary`, and the set of `preloadedDependencies`.
4. Add one Range test: request a file under `/h5p/content/{sid}/…` with `Range: bytes=0-99`. Expect status 206, a `Content-Range` header and a body of 100 bytes.
5. Do not change server code to make a case pass. Write down each failing case instead: fixture, library set, URL or field, what was expected, what came back.

**Done when**

- `cargo test -p h5p-core -- --include-ignored` runs the new tests.
- The report has a table of fixture × library set with pass or fail per step.
- The `H5P.QuestionSet 1.20` case is described separately: which version the server resolved under `v128`, and what `preloadedDependencies` contains after the save (this is the evidence for R3).

### WP-05 Manual WKWebView checklist (for a person)

**Goal:** confirm what only a person can see. An agent prepares nothing here; the list is for the owner. Run it after WP-01 and WP-03, with the app log visible.

1. The editor and the preview load at all (R1).
2. For each fixture: the editor shows the form, Preview shows the content, Split shows both.
3. Type into a text field: the title bar shows `●`. Save with Cmd+S: the `●` goes away and the status bar says "Saved".
4. Upload an image, an `.mp3` and an `.mp4` into a content type that takes them. The image shows its size and can be cropped. The video plays and can be seeked forward and back.
5. Rich text: bold, a link, a table. Save, close, re-open: the formatting is there.
6. Open the `H5P.QuestionSet 1.20` fixture with the `v128` set. Note whether the editor shows an upgrade message and whether the content is complete.
7. Open a saved file in Moodle (or another H5P host) and run it through `h5p-export-cli`.
8. For each item write "works", "fails: …" or "not tried". Attach the log lines for failures.

Compound types (Interactive Book, Course Presentation, Interactive Video, Column, Dialog Cards, Image Hotspots) cannot be checked until fixtures exist (Q2).
