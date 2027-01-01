# Serve-time compatibility hotfixes (`crates/h5p-core/src/compat.rs`)

H5P Studio runs third-party JavaScript it does not maintain: H5P Core, the H5P Editor, and the content type libraries users install from the Hub or from `.h5p` files. When an upstream release breaks editing and no fixed release exists yet, H5P Studio can correct the code **in the HTTP response of its loopback server** and in its HTML and SCORM exports. This document explains how that works, lists the current hotfixes, and describes how to add or retire one.

## How it works

- `compat::HOTFIXES` is a static table. Each entry has:
  - a **target**: either `Library { machine_name, file }` (any version of that library) or `Core { file }` (a path below `/h5p/core/`);
  - an exact `find` snippet and its `replace` text;
  - a `reason` with upstream links.
- When the server sends a targeted file, it replaces the snippet (first occurrence). If the snippet is not in the file, the file is sent unchanged. A hotfix therefore does nothing for older releases that never had the bug, and nothing for newer releases in which upstream fixed it.
- Library folders on disk and saved `.h5p` packages keep the original files. HTML and SCORM exports inline the patched library files (`build_export_bundle` in `crates/h5p-export/src/bundle.rs`), so exported content behaves like the app's preview. Core hotfixes don't reach exports: the patched core file is editor-only.
- Hotfixes may target JavaScript or CSS files.
- Where the patching happens (`crates/h5p-core/src/server/mod.rs`):
  - library files: `serve_library_file` → `serve_library_asset`, for both the session route `/h5p/libraries/{session}/{lib}/{file}` and the global route `/h5p/libraries/{lib}/{file}`;
  - core files: `build_router` adds one explicit route per `compat::core_files()` entry, ahead of the plain `ServeDir` for `/h5p/core`.
- Patched files are sent with the same `Cache-Control: public, max-age=86400, immutable` header as other library and core files. The URL prefix is a new secret on every launch, so the webview never reuses an unpatched copy that an older app version served.

## Current hotfixes

### 1. H5PEditor.DragQuestion: missing `dragHandleVisibility` field (issue #2)

| | |
|---|---|
| Target | library `H5PEditor.DragQuestion`, file `H5PEditor.DragQuestion.js` |
| Affected releases | 1.10.23 – 1.10.27 (current at the time of writing), the "new design" release that goes with H5P.DragQuestion 1.15 |
| Upstream | [h5p-editor-drag-question#65](https://github.com/h5p/h5p-editor-drag-question/issues/65) (also hits Moodle: MDL-88883), fix pending in [PR #66](https://github.com/h5p/h5p-editor-drag-question/pull/66) |

**Symptoms.** A user opens content that uses H5P.DragQuestion 1.14 or older (for example a Question Set made a few years ago) while the new editor library is installed. The library resolver picks the newest installed minor version of `H5PEditor.DragQuestion 1.x`, so the old content always gets the new editor once it is in the library store. It usually arrives with a recent `.h5p` package, because H5P Studio adds the libraries of opened packages to the store, or from a custom Hub. The official Hub still offered the unaffected 1.10.21 at the time of writing. Then:
- the first Drag and Drop editor shows an empty task area (no drop zones, no draggable texts), while the preview is correct;
- every further Drag and Drop editor stays on "Loading, please wait…".

**Cause.** Inside `parent.ready(...)` the editor runs

```js
const dragHandleCheckbox = H5PEditor.findField('behaviour/dragHandleVisibility', parent.parent).$item.find('input');
```

The `behaviour/dragHandleVisibility` field exists only in the semantics of H5P.DragQuestion 1.15+. For older content `findField` returns `false`, and reading `.$item` throws a `TypeError`. The exception stops the editor's set-up. It also breaks H5P's `loadLibrary` callback queue: callbacks queued behind the failing one never run, so later Drag and Drop editors never load (the follow-up error is `this.readies.push` in `H5PEditor.Wizard`).

**Hotfix.** When the field is missing, the lookup falls back to an unchecked stand-in checkbox:

```js
const dragHandleCheckbox = (H5PEditor.findField('behaviour/dragHandleVisibility', parent.parent) || { $item: H5P.jQuery('<div><input type="checkbox"></div>') }).$item.find('input');
```

The rest of the upstream code works unchanged and calls `setDragHandleVisibility(false)`, so the editor shows no drag handles, as in the old player. When the content is saved, H5P's upgrade script for DragQuestion 1.15 also sets `dragHandleVisibility = false` for old content.

### 2. H5P Core: content upgrade throttled by nested `setTimeout(0)`

| | |
|---|---|
| Target | core file `js/h5p-content-upgrade-process.js` (`asyncSerial`) |
| Affected releases | H5P Core 1.28.0 (bundled) |
| Upstream | [h5p-php-library `js/h5p-content-upgrade-process.js`](https://github.com/h5p/h5p-php-library/blob/master/js/h5p-content-upgrade-process.js) |

**Symptoms.** Saving or exporting old content fails with "Save failed: Timed out waiting for H5P Editor response". The editor itself works.

**Cause.** On save, the H5P Editor (`getContent`) upgrades content to the newest installed library versions. `H5P.ContentUpgradeProcess` visits every semantics field and list item and moves on with `setTimeout(fn, 0)` "for the stack to clear". Browsers enforce a minimum delay of 4 ms on nested zero-delay timers, so the upgrade takes at least 4 ms × the number of fields. For the Question Set from issue #2 (11 questions, 8 of them Drag and Drop) that was 13.6 s in Chromium and 22.7 s in WebKitGTK. The UI (`requestEditorContent` in `ui/src/main.ts`) gives up after 10 s. The editor is not reloaded after a save, so every save of such a document hit the timeout again.

**Hotfix.** `asyncSerial` moves on with a `MessageChannel` task instead. Like a timer, that is a real task, so the stack still clears, but it has no minimum delay (falls back to `setTimeout` without `MessageChannel`). The same upgrade now takes 0.76 s in WebKitGTK and about 76 ms in Chromium. Upgrade scripts, their order and their results are unchanged.

### 3. Drag and Drop styles: span rules that hit MathJax formulas (issues #1, #9)

| | |
|---|---|
| Targets | `H5P.Components` `dist/h5p-components.css`, `H5P.DragQuestion` `css/dragquestion.css`, `H5PEditor.DragQuestion` `H5PEditor.DragQuestion.css` (three rules) |
| Affected releases | the "new design" releases: H5P.Components 1.0 (1.0.97 at the time of writing), H5P.DragQuestion 1.15 (1.15.37), H5PEditor.DragQuestion 1.10 (1.10.27) |
| Upstream | [h5p-components](https://github.com/h5p/h5p-components), [h5p-drag-question](https://github.com/h5p/h5p-drag-question), [h5p-editor-drag-question](https://github.com/h5p/h5p-editor-drag-question); no upstream issue yet. Drupal shows the same problem. |

**Symptoms.** LaTeX formulas in Drag and Drop elements, typeset by H5P.MathDisplay 1.0 (MathJax 2), are torn apart: parts of a formula land on separate lines and the formula spills out of its element. It shows in the player for content that uses DragQuestion 1.15 (H5P Studio upgrades content to it on save) and on the editor canvas.

**Cause.** These rules style every `span` inside a draggable:

| File | Selector | What breaks formulas |
|---|---|---|
| `dist/h5p-components.css` | `.h5p-theme .h5p-draggable span:not(.h5p-hidden-read)` | `display: block`, `line-height: 1`, padding |
| `css/dragquestion.css` | `.h5p-dragquestion .h5p-draggable span:not(.h5p-hidden-read)` | `display: inline-block`, `width: 100%`, `line-height: 1`, padding |
| `H5PEditor.DragQuestion.css` | `.h5p-dragquestion-editor .h5p-draggable span` | `display: inline-block`, `width: 100%`, `line-height: 1` |
| `H5PEditor.DragQuestion.css` | `.h5p-dq-element .h5p-draggable span` | padding |
| `H5PEditor.DragQuestion.css` | `.h5p-dq-element span` | `line-height: 1em` |

MathJax 2's CommonHTML output builds a formula from nested spans (`.mjx-chtml` → `.mjx-math` → `.mjx-mrow` → …) and relies on its own `display`, `line-height` and padding for them. The rules above are more specific than MathJax's, so every nested span became a block or a full-width box, with padding added at each level.

**Hotfix.** Each of the five selectors gets `:not(:where(.MathJax_Preview,.MathJax_CHTML,.MathJax_CHTML *,.MathJax,.MathJax *,.MathJax_SVG,.MathJax_SVG *))` (macro `not_mathjax!` in `compat.rs`), which excludes the output of every MathJax 2 renderer. `:where()` adds no specificity, so for all other spans each rule wins exactly where it won before. MathDisplay 1.0.50+ (MathJax 3) renders into `mjx-*` custom elements, which these rules never matched.

**Verification.** A Drag and Drop task built from the issue #2 quiz (19 elements, 10 with LaTeX), measured in WebKit and Chromium (formula box against element box):

| | Without the hotfix | With the hotfix |
|---|---|---|
| Player, DragQuestion 1.15 | 10 of 10 formulas outside their element | 0 of 10 |
| Editor canvas (MathDisplay loaded as editor add-on) | 10 of 10 outside | 0 of 10 |

Tests: unit tests in `compat.rs` against the shipped rules, `drag_and_drop_stylesheets_are_served_without_mathjax_span_rules` in `tests/library_hotfixes.rs` (CSS served patched as `text/css`), and `export_applies_the_library_hotfixes_the_player_gets` in `crates/h5p-export/tests/html_export.rs`.

### 4. H5P.DragNBar: MathJax 4 formulas swallow double clicks in the editor (issue #9)

| | |
|---|---|
| Target | library `H5P.DragNBar`, file `styles/drag-n-bar.css` (anchored on the comment `/* Display outline on label for h5p nil */`) |
| Affected releases | H5P.MathDisplay builds that bundle MathJax 4 (1.0.40 and 1.0.50 tested), together with any DragNBar-based editor: Drag and Drop, Course Presentation, Interactive Video |
| Upstream | [h5p-drag-n-bar](https://github.com/h5p/h5p-drag-n-bar), [h5p-math-display](https://github.com/h5p/h5p-math-display) |

**Symptoms.** With a recent MathDisplay installed, double-clicking a typeset formula on the editor canvas does nothing. Double-clicking beside the formula opens the element as usual.

**Cause.** MathJax 4's accessibility explorer makes each formula (`mjx-container`) focusable and stops `click` and `dblclick` from bubbling up (`mousedown` still does). The editors open an element on a `dblclick` handler on the element, which never fires. MathJax 2 (the legacy MathDisplay 1.0.5) does not do this. MathDisplay builds with MathJax 3 were not tested.

**Hotfix.** Adds one rule before the anchor comment:

```css
.h5peditor .h5p-dragnbar-element mjx-container {
  pointer-events: none;
}
```

Formulas on the editor canvas then pass clicks to their element, so double-clicking, dragging and resizing work as for plain text. `.h5peditor` keeps the player untouched. The anchor comment gets a suffix, so the replacement does not contain the snippet.

**Verification.** MathDisplay 1.0.40 (MathJax 4.0.0), WebKit: double-clicking the formula in the first Drag and Drop element opened the text field after the hotfix and not before. The same edit-and-save check passed in the Course Presentation editor (WebKit) and the Interactive Video editor (Chromium), with MathDisplay 1.0.5 and 1.0.40. With the bundled 1.0.50 (MathJax 4.1.3), edit and save passed in the Drag and Drop editor (Playwright WebKit and Chromium).

### 5. H5P.Video: YouTube videos play sound but show no picture (issue #8)

| | |
|---|---|
| Target | library `H5P.Video`, file `scripts/youtube.js` |
| Affected releases | 1.6.60 – 1.6.76 checked. The official Hub (`https://api.h5p.org/v1`) delivered 1.6.66 with Interactive Video 1.27.9 on 2026-12-29 |
| Upstream | [h5p-video#175](https://github.com/h5p/h5p-video/issues/175), fixed in 1.6.79 by [PR #171](https://github.com/h5p/h5p-video/pull/171). According to the issue, the Hub at `api.h5p.org` no longer gets updates |

**Symptoms.** In Interactive Video (and other content with H5P.Video), a YouTube video plays with sound, the timeline runs, but the video area stays black. Uploaded MP4 files are not affected.

**Cause.** After creating the player, `create` positions YouTube's iframe over its 16:9 placeholder:

```js
player.g.style = "position:absolute;top:0;left:0;width:100%;height:100%;";
```

`g` is a minified, internal name in YouTube's player API. YouTube changed it, so the line throws a `TypeError`. The iframe stays in the normal flow, directly below the placeholder, where the wrapper's `overflow: hidden` cuts it off.

**Hotfix.** `player.getIframe().style = …`, the documented getter, exactly as upstream does since 1.6.79. YouTube's constructor creates the iframe synchronously, so it exists at this point.

**Existing exports.** HTML and SCORM files exported earlier still contain the broken line. Export the content again to fix them. Saved `.h5p` files keep the original library, as with every hotfix: they work in H5P Studio, and on other platforms they depend on the H5P.Video version installed there.

**Verification.** Interactive Video 1.27.9 from the official Hub (H5P.Video 1.6.66) with a YouTube video, served by H5P Studio's server and played in Playwright WebKit on macOS. With the hotfix, the picture also shows in the system WKWebView (the engine Tauri uses on macOS); in step 2 of the editor, the YouTube frame sits in the video area there (not played):

| | Without the hotfix | With the hotfix |
|---|---|---|
| Video area (top, height) | 28, 475 px | 28, 475 px |
| YouTube iframe (top, position) | 503 px, `static` | 28 px, `absolute` |
| Picture | black, sound plays | visible |
| JavaScript errors | `TypeError` at `player.g.style` | none |

Tests: unit test in `compat.rs`; `youtube_player_is_served_with_the_public_iframe_getter`, `fixed_youtube_player_is_served_unchanged` and `saved_package_keeps_the_original_youtube_player` in `crates/h5p-core/tests/library_hotfixes.rs`; one test each for the HTML and the SCORM export in `crates/h5p-export/tests`.

## Verification for issue #2

Reproduced and verified in Docker with Ubuntu 24.04 and WebKitGTK 2.52.6 (the reporter's version, the engine Tauri uses on Linux):
- the reporter's package "Quiz zur Spannungsformel eines unbelasteten idealen Transformators" (QuestionSet 1.17, DragQuestion 1.13);
- the new-design library set: QuestionSet 1.21, DragQuestion 1.15.37, H5PEditor.DragQuestion 1.10.27.

| | Before | After |
|---|---|---|
| First Drag and Drop editor | empty: 0 elements, 0 drop zones | 19 elements, 8 drop zones |
| Second and third Drag and Drop editor | stuck on "Loading, please wait…" | load: 6/4 and 14/6 elements/drop zones |
| JavaScript errors | `TypeError` in `H5PEditor.DragQuestion.js:50`, then `this.readies.push` in `Wizard.js` | none |
| Save (strict content request) | 22.7 s, beyond the 10 s timeout | 0.76 s; all 11 questions, elements and drop zones intact |

Automated tests:
- unit tests in `compat.rs` (each hotfix applies, does not apply twice, leaves fixed upstream code and other files alone; table sanity);
- `crates/h5p-core/tests/library_hotfixes.rs` (patched responses through the real router for library and core routes, unchanged neighbours, content type and cache headers, 404 for missing files, files on disk untouched).

## Adding a hotfix

1. Reproduce the bug and find the upstream issue or PR. Prefer an upstream fix; use a hotfix only when users are blocked until upstream releases one.
2. Choose the smallest `find` snippet that is unique and specific to the buggy code. Include surrounding text (for example a comment line) when the statement alone is ambiguous. The replacement must not contain the snippet; the `hotfixes_are_well_formed` test checks this.
3. Keep the replacement behaviour-preserving for content the upstream code already handled. Explain the reason and link upstream in `reason`.
4. Add a unit test with the real upstream text, and extend `tests/library_hotfixes.rs` if a new kind of target or file type is involved.
5. Check that the snippet occurs exactly once in the real file (library from the Hub, or core from `scripts/fetch-h5p-core.sh`).
6. Document it in this file.

## Retiring a hotfix

A hotfix becomes a no-op once the fixed upstream code is installed. It can be removed when:
- core hotfixes: the bundled H5P Core (see `assets/h5p/core-1.28.toml` and `scripts/fetch-h5p-core.sh`) contains the fix;
- library hotfixes: the fixed library version has been on the official Hub long enough that users are unlikely to still have an affected version installed. Keeping a stale entry costs one string search per request of that one file.
