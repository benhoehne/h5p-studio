# Serve-time compatibility hotfixes (`crates/h5p-core/src/compat.rs`)

H5P Studio runs third-party JavaScript it does not maintain: H5P Core, the H5P Editor, and the content type libraries users install from the Hub or from `.h5p` files. When an upstream release breaks editing and no fixed release exists yet, H5P Studio can correct the code **in the HTTP response of its loopback server**. This document explains how that works, lists the current hotfixes, and describes how to add or retire one.

## How it works

- `compat::HOTFIXES` is a static table. Each entry has:
  - a **target**: either `Library { machine_name, file }` (any version of that library) or `Core { file }` (a path below `/h5p/core/`);
  - an exact `find` snippet and its `replace` text;
  - a `reason` with upstream links.
- When the server sends a targeted file, it replaces the snippet (first occurrence). If the snippet is not in the file, the file is sent unchanged. A hotfix therefore does nothing for older releases that never had the bug, and nothing for newer releases in which upstream fixed it.
- Only the HTTP response changes. Library folders on disk, saved `.h5p` packages and HTML/SCORM exports contain the original files.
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
4. Add a unit test with the real upstream text, and extend `tests/library_hotfixes.rs` if a new kind of target is involved.
5. Check that the snippet occurs exactly once in the real file (library from the Hub, or core from `scripts/fetch-h5p-core.sh`).
6. Document it in this file.

## Retiring a hotfix

A hotfix becomes a no-op once the fixed upstream code is installed. It can be removed when:
- core hotfixes: the bundled H5P Core (see `assets/h5p/core-1.28.toml` and `scripts/fetch-h5p-core.sh`) contains the fix;
- library hotfixes: the fixed library version has been on the official Hub long enough that users are unlikely to still have an affected version installed. Keeping a stale entry costs one string search per request of that one file.
