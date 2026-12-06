# H5P Studio — Rewrite Plan & Architecture

> **Target repository:** `https://github.com/benhoehne/h5p-studio` (`/Volumes/LUCARIO/Github/h5p-studio`)
> **Primary target:** macOS Apple Silicon (`arm64`), designed from day one to expand cleanly to macOS Intel, Windows, and Linux.
> **Core goals:** Reliability, speed, low footprint, zero data loss, first-class **H5P Core 1.28** support, and 100% owned code.
> **Last reviewed:** 2026-12-06 against commit `8fa6bb8`.
> **Companion document:** `implementation-guide.md` (work packages `WP-xx` for implementing agents).

Labels used in this document:

- **Verified**: reproduced on 2026-12-06 by running a command or reading the code at `8fa6bb8`.
- **Inferred**: follows from reading the code, not yet observed at runtime.
- **Claimed**: stated in the original Phase 0 write-up, not reproduced in the review.
- **Open**: needs a decision or a fact nobody has yet.

---

## 1. Why a Clean Rewrite

This section is kept from the original plan. The statements about the Lumi fork and `h5p-cli` were not re-checked in the 2026-12-06 review, except the library counts and sizes, which match.

### Problems in the Electron Lumi Fork (`Lumi_v128`)
- **Black-box frontend (`client/`, 26 MB):** Pre-compiled minified bundle with no source in the repo; trivial changes required patching hashed JS bundles, and upstream UI bugs (e.g. double `PATCH` requests per save) could not be cleanly fixed.
- **Fragile IPC loop:** Menu → `BrowserWindow.getFocusedWindow()` → URL scraping for `contentId` → Socket.IO emit → HTTP `PATCH` (twice) → Socket.IO `save` → ZIP export → snackbar emit. Breaks with multiple windows and stalls on mid-chain errors.
- **Data-loss hazards:** Closing a window deletes working content immediately without checking dirty state or waiting for an in-flight save; `temporaryFileLifetime` was set to 1 minute (`1 * 60 * 1000`); Express 4 async handlers lacked `try/catch` and returned HTTP 200 on errors.
- **Heavy SaaS backend & bloat:** `@lumieducation/h5p-server` assumes a multi-tenant web LMS, lags behind Core 1.28 (requiring runtime monkey-patching of `node_modules`), fails offline against the H5P Hub, and its `h5p-html-exporter` strips CSS nesting used by Core 1.28. Copying 160+ library folders (~68 MB) on startup + Electron (~383 MB `dist/`) caused slow startup and high RAM usage.

### Why Not Build on `https://github.com/h5p/h5p-cli`
- `h5p-cli` is a great **protocol reference** (proving the local H5P backend is only ~12–15 routes, plus Split View and learner-state resume/reset), **not** a reliable runtime foundation:
  - Maps libraries only by `machineName` (`output[id] = folder`), making it **impossible to host multiple `major.minor` versions of the same library side by side** (our bundled libraries have 12 multi-version libraries such as `H5P.Question`, `H5P.InteractiveBook`, `H5P.CoursePresentation`).
  - Built around a single global mutable `session` object, synchronous `fs.*Sync` I/O in HTTP handlers, `execSync('git clone ...')`, and Node.js + Express packaging overhead.

Two of the hazards listed above currently exist in our own code as well: sessions are dropped without a dirty check (D8) and HTTP handlers do synchronous file I/O (D10). See section 3.3.
---

## 2. Target Architecture

H5P Core 1.28, Editor 1.28 and the content types are HTML/CSS/JS running inside iframes, so a WebView is required, **but Electron, Node.js, Express, Socket.IO, and `h5p-server` are not.**

Scale (Verified): the merged `v128` view holds 164 unique `(machineName, major, minor)` library ids (144 folders in `libraries/`, 71 in `libraries-v128/`). About 60 machine names are runnable content types (approximate, from a grep over `library.json`). The original text said "160+ content types"; 160+ is the number of libraries.

| Layer | Technology | Responsibility |
| --- | --- | --- |
| **Core Engine** | **Rust (`crates/h5p-core`)** | OS-agnostic H5P engine: asset manifest, layered multi-version library store, safe ZIP open/atomic save, `DocumentSession` state machine, embedded `axum` loopback server, and (Phase 3) Core 1.28-safe HTML/SCORM exporter. |
| **Desktop Shell** | **Tauri v2 (`crates/app-tauri`)** | Native macOS `WKWebView` (no Chromium bundle), native menus, native Open/Save dialogs, `.h5p` Finder file association, IPC commands. Portable to Windows (`WebView2`) and Linux (`WebKitGTK`). |
| **App Chrome UI** | **Thin TypeScript + Vite (`ui/`)** | Owned, minimal frontend with no framework. Toolbar, Editor / Preview / Split View, editor width selector, `v128`/`classic` library switcher, dirty state. Bundle size must be re-measured after D1 is fixed. |
| **Headless CLI** | **Rust (Phase 3)** | Reuses `h5p-core` directly for batch HTML/SCORM export, package validation, and library inspection. Proposed crate name `h5p-studio-cli`, to avoid confusion with the upstream `h5p/h5p-cli` project discussed in section 1. |

### Key Architectural Invariants

Each invariant is followed by its state at `8fa6bb8`.

1. **Hybrid transport.**
   - **Tauri IPC** for privileged desktop actions (open/save dialogs, atomic saves, dirty state, window/session lifecycle, library set switching).
   - **Embedded `axum` HTTP server on `127.0.0.1:0`** for H5P iframes, AJAX, and media. This gives standard same-origin iframe behaviour, CKEditor asset loading, and HTTP `206 Partial Content` byte-range seeking for `<video>`/`<audio>` without `WKURLSchemeHandler` quirks.
   - *State:* both halves exist in Rust. The combination has not run in the real app, because the UI code that sets the iframe URLs never executes (D1). See risk R1.
2. **Layered multi-version library store, no file copying.**
   - Keyed by `(machineName, majorVersion, minorVersion)`; several versions coexist.
   - Precedence, highest first: user overlay (`~/Library/Application Support/com.benhoehne.h5p-studio/libraries/`), then `libraries-v128/` (only when the `v128` set is selected), then `libraries/` (`classic`), then libraries embedded in the opened `.h5p` (fallback so unfamiliar packages still open).
   - *State (Verified):* `LibraryStore::merged_view` implements exactly this order. No files are copied, but the whole index is cloned on every request (D10). When the exact minor version is missing, `resolve` silently returns the highest minor of the same major (risk R3).
3. **Explicit `DocumentSession` state machine and atomic saves.**
   - Each open document has a `Uuid`, an isolated work directory, a per-session `tokio::sync::Mutex` save lock, `source_path`, `library_set`, and a `dirty` flag.
   - Save flow: one `editor.getContent()` call → promote `#tmp` media into `content/` → write `content.json` and `h5p.json` → stream ZIP to sibling `.<file>.<uuid>.tmp` → `sync_all()` → atomic `rename()`.
   - Temporary uploads live in the session `tmp/` folder until saved or closed (no expiry timer).
   - *State (Verified):* the flow is implemented. Gaps: D4, D5, D6 (silent omissions and missing durability steps), D7 (dirty flag unreliable), D8 (sessions dropped without checks).
4. **Declarative core asset manifest (`assets/h5p/core-1.28.toml`).**
   - Lists the Core 1.28.0 and Editor 1.28.2 CSS/JS assets. Goal: upgrading to Core 1.29+ means new assets plus one TOML file.
   - *State (Verified):* the manifest is loaded and used, but it is not yet the single source (D13).
5. **No blocking work on the main thread or inside async handlers.** *(new)* ZIP extraction, package writing and file reads/writes run in `spawn_blocking` or async commands. *State:* violated (D10).
6. **The loopback server is not an open local API.** *(new)* Requests need a per-launch secret, and cross-origin access is limited to the app shell. *State:* violated (D9).
7. **A save never loses data silently.** *(new)* If a file or library that the content references cannot be written, the save fails with a message naming it; the previous file on disk stays untouched. *State:* violated (D4, D5).
---

## 3. Current Status — Phase 0

Committed and pushed to `benhoehne/h5p-studio` (`main`, commit `8fa6bb8`). The review on 2026-12-06 changed no code.

**Summary:** the Rust engine (`crates/h5p-core`) is in place and its three tests pass. The desktop app is not functional at this commit because the UI entry point never runs (D1). Phase 0 is therefore *not* complete; Phase 0.1 in section 4 closes the gap.

### 3.1 Verified on 2026-12-06

- `cargo test --release -p h5p-core`: 3 passed in 0.14 s. Scan output: `v128=164 classic=144 libraries in 18 ms` (warm file cache; the original write-up measured 127 ms).
- `tsc --noEmit` in `ui/`: exit code 0.
- `target/release/h5p-studio-app`: 13,822,864 bytes.
- Asset sizes in `../Lumi_v128/assets/h5p`: `core` 2.0 MB, `editor` 11 MB, `libraries` 49 MB, `libraries-v128` 19 MB (81 MB in total).
- 12 machine names exist in two versions across the two sets: `H5P.Audio`, `H5P.Column`, `H5P.CoursePresentation`, `H5P.DragNBar`, `H5P.DragQuestion`, `H5P.ImageHotspots`, `H5P.InteractiveBook`, `H5P.InteractiveVideo`, `H5P.Question`, `H5P.QuestionSet`, `H5P.Table`, `H5PEditor.ColorSelector`.
- Code present in `crates/h5p-core`:
  - `manifest.rs` and `assets/h5p/core-1.28.toml`
  - `libraries.rs`: parallel `rayon` scan, multi-version resolution, dependency ordering
  - `package.rs`: zip-slip-safe extraction, library discovery in `content.json`, temp file + `sync_all` + `rename` writer
  - `session.rs`: `WorkspaceManager`, `DocumentSession`, `#tmp` promotion, save lock
  - `server/`: `/view/editor/{sid}`, `/view/player/{sid}`, `/h5p/ajax/{sid}` GET/POST, `/h5p/libraries/{first}/{*rest}`, `/h5p/content/{sid}/*`, `/h5p/tmp/{sid}/*`, `content-user-data` get/set/reset, file serving through `tower-http` `ServeFile`
- Code present in `crates/app-tauri`: menu definition, nine IPC commands, Open/Save As dialogs, `argv` and `RunEvent::Opened` handling.

### 3.2 Statements from the original Phase 0 section that do not hold

- *"Native macOS menus, native Open/Save As dialogs, CLI & Finder open-file wiring, Edit / Preview / Split View, width selector, instant toggle: implemented and verified."* The Rust side exists; nothing in the UI calls it (D1). The app was not launched during the review; the conclusion comes from the source and from the built bundle.
- *"UI bundle 2.93 kB JS."* The number is correct (2,926 bytes), but it is the size of a bundle from which the bundler removed all application logic as unreachable. The real size is unknown until D1 is fixed. `README.md` says "~15 KB".
- *"13 MB"* is the bare executable. No `.app` bundle has been built (`cargo tauri` is not installed and `@tauri-apps/cli` is not a dependency). With the 81 MB of H5P assets a self-contained app will be roughly 95 MB before compression (estimate).
- *"HTTP Range support"* and *"Finder file association"* are **Claimed**: no test sends a `Range` header, and file associations only take effect in a bundled `.app`.
- *"3/3 passing"* is true on this machine. The main test reads `/Volumes/LUCARIO/Github/Lumi_v128/assets/h5p` and a fixture in `h5p-export-cli`, and returns early (reported as passed) when either is missing (D2).

### 3.3 Known defects and gaps

Severity describes user impact. The work package that fixes each item is named at the end of the item.

- **D1 (blocker, Verified) UI entry point is dead code.** In `ui/src/main.ts` the body of `setViewMode` (line 124) is not closed after line 128; its last five lines sit at the end of the file (303–307). Everything from `doNew` to `init`, the `message` listener and the `void init()` call is nested inside the `forEach` callback of `setViewMode`, and nothing calls `setViewMode` at top level. The file is valid TypeScript, so `tsc` passes. `ui/dist/assets/index-DhYt5a6M.js` contains none of the IPC command names. → WP-01
- **D2 (high, Verified) Tests depend on absolute paths outside the repo and pass when the data is missing.** `crates/h5p-core/tests/integration_v128.rs` lines 29–34. → WP-02
- **D3 (high, Verified) The repo is not self-contained.** H5P assets are gitignored and found through hard-coded `../Lumi_v128/assets/h5p` candidates in `manifest.rs`. There are no fetch scripts, no CI and no bundling tool. → WP-02, WP-03, WP-40
- **D4 (high, Verified) Save can drop files silently.** `add_dir_to_zip` discards directory-walk errors (`filter_map(|e| e.ok())`). `promote_tmp_files` rewrites an `…#tmp` path even when the uploaded file is missing, which saves a dangling reference. → WP-10
- **D5 (high, Verified) Missing libraries are skipped silently.** `visit_deps` returns without error when a library cannot be resolved, so a saved package can reference libraries it does not contain, and the player renders without them. → WP-10
- **D6 (medium, Verified) Durability steps missing.** No `fsync` of the parent directory after `rename`; the temp file stays behind when `rename` fails; the written archive is not checked before it replaces the old file. → WP-10
- **D7 (high, Inferred) Dirty tracking misses edits.** `editor_bridge.js` only listens for DOM `input` and `change`. Drag and drop, reordering, delete buttons and rich-text edits may fire neither. → WP-20
- **D8 (high, Verified) Sessions are dropped without checks.** `close_session`, `new_document` and `open_document*` remove the previous session without looking at `dirty` or the save lock. The only guard is `window.confirm` in the UI. → WP-21
- **D9 (high, Verified) Loopback server is open.** `CorsLayer` allows any origin, method and header; there is no token and no `Host` check. Session routes need an unguessable UUID; `/h5p/core`, `/h5p/editor`, `/h5p/libraries/<lib>/…` and `/health` need nothing. → WP-12
- **D10 (medium, Verified) Blocking work in the wrong places.** `bootstrap_app`, `open_document` and `apply_preview_state` are synchronous Tauri commands (these run on the main thread) and do ZIP extraction or file writes. HTTP handlers use `std::fs`. Uploads are read fully into memory (`field.bytes()`, limit 512 MB). `merged_view` clones the library index on every request, including every static library file. → WP-13
- **D11 (medium, Verified) Learner state is neither stored nor restored.** The page data has no `H5PIntegration.user`, and H5P core skips every user-data request in that case (`h5p.js` line 2395, "Not signed in."). `render_player` also always sends `contentUserData: [{ "state": "{}" }]`. The `content-user-data` routes exist, but the player never calls them. → WP-14
- **D12 (medium, Verified) Editor language is fixed to English.** `language/en.js` is hard-coded in the manifest and in `render_editor`; `?lang=` only sets `H5PIntegration.editor.language`. The editor ships 30 language files. → WP-15
- **D13 (low, Verified) Manifest is not the single source.** `editor_host_scripts` is defined but unused (the host scripts are hard-coded in `render.rs`); `load_from_file` is unused; `embedded_v128()` is hard-wired in `main.rs`. → WP-15
- **D14 (medium, Inferred) Finder "open" on cold start is probably lost.** `RunEvent::Opened` emits `open-file-path` immediately; the listener is registered later in `init()`. Only the first URL is handled. → WP-22
- **D15 (low, Verified) `bootstrap_app` creates a new session on every call** (for example after a webview reload) and never closes the old one. → WP-21
- **D16 (low, Verified) Hub UI is enabled but its actions fail.** `hubIsEnabled: true`, while `library-upload`, `library-install` and `get-content` return HTTP 400. → WP-16
- **D17 (low, Verified) No limits on archive extraction** (entry count, uncompressed size). → WP-16
- **D18 (medium, Verified) Two things block multi-window.** Menu events are emitted to all windows (`handle.emit("menu-action", …)`), so every window would react to Save. The capability file grants IPC permissions to the window label `main` only. → WP-22
- **D19 (low, Verified) Documentation drift.** `README.md` names a `libraries-classic` layer (the directory is `libraries`) and gives a different UI size than the plan. → WP-01
- **D20 (low, Verified) No formatter or linter has run on the code.** `rustfmt`, `clippy` and `rustup` are not installed on the development machine (`cargo fmt` and `cargo clippy` answer "no such command"). → WP-03

### 3.4 How to run and test locally

```bash
cd /Volumes/LUCARIO/Github/h5p-studio
export PATH="$HOME/.cargo/bin:$PATH"

# Core tests (need H5P assets; today they are found in ../Lumi_v128/assets/h5p)
cargo test --release -p h5p-core -- --nocapture

# Build UI and app, then launch with a real Core 1.28 .h5p file
npm --prefix ui ci && npm --prefix ui run build
cargo build --release -p h5p-studio-app
./target/release/h5p-studio-app \
  /Volumes/LUCARIO/Github/h5p-export-cli/test/fixtures-v128/TEST_M01_Guess_1.h5p
```

Until WP-01 is merged the window shows the toolbar and two empty panes.
---

## 4. Phased Implementation Roadmap

Every item has a "done when" condition that can be checked with a command or a named observation. Work package ids refer to `implementation-guide.md`, which has the steps for WP-01 to WP-24, WP-30 and WP-40. WP-31 to WP-34 get their steps from the design in WP-30; WP-41 and WP-42 are not specified yet.

### Phase 0.1 — Make Phase 0 true (next step)
- [ ] **WP-01 Fix the UI entry point (D1, D19).** Done when the built bundle contains the IPC command names. The runtime check (the app requests `/view/editor/<sid>`) needs a person until WP-03 adds request logging.
- [ ] **WP-02 Self-contained assets, fixtures and honest tests (D2, D3).** Port `scripts/fetch-h5p-core.sh` and `scripts/sync-libraries-v128.sh` from `Lumi_v128` (moved here from Phase 4, because nothing is reproducible without them). Done when no test contains an absolute path, the engine tests run on a small synthetic library set inside the repo, and tests that need the real H5P assets fail (instead of passing) when the assets are missing.
- [ ] **WP-03 CI and observability (D3, D20).** Blocked on Q6 for the formatter and linter part. Format, lint, test and UI build on every push; request logging in the server; JavaScript errors from the H5P iframes forwarded to the Rust log. Done when a JS error thrown in the player appears in the app log.

### Phase 0.5 — Real-content verification
Split into a part agents can run and a part that needs a person in front of the app.
- [ ] **WP-04 Automated protocol smoke tests.** For every fixture and both library sets: open, render player and editor pages, request every asset URL they reference, save, re-open, compare `content.json` and the media list. One test sends a `Range` header and expects `206`.
- [ ] **WP-05 Manual WKWebView checklist.** First item: the loopback iframes load at all (R1). Then:
  - compound types: Interactive Book, Course Presentation, Interactive Video, Question Set, Column, Dialog Cards, Image Hotspots, Guess the Answer
  - rich-text editing: toolbars, tables, links
  - media upload and playback: image dimensions and cropping, `.mp3`/`.m4a`, `.mp4`/`.webm` with seeking
  - opening an older minor version under `v128` (R3)
  - saved output opens in H5P Studio, in Moodle, and in `h5p-export-cli`
  - Removed from the original list: math through `H5P.MathDisplay`. Neither library set contains that library or any library with an `addTo` entry (Verified), so there is nothing to test until a user installs one.
  - Blocked on fixtures for most of the listed types (Q2).

### Phase 1 — Core Engine Hardening (`crates/h5p-core`)
- [ ] **WP-10 Save integrity (D4, D5, D6).** Done when tests show: an unreadable file, a missing upload or a missing library fails the save with a message naming it, and the previous file on disk is byte-identical afterwards.
- [ ] **WP-11 Unused media pruning on save.** Leave out files under `content/` that `content.json` no longer mentions. Conservative rule: a file is kept if its relative path occurs anywhere in a string value of `content.json`. Files are left out of the archive only, never deleted from the work directory. Done when an unedited fixture saves with zero files left out and a deleted image is left out.
- [ ] **WP-12 Server lockdown (D9).** Per-launch secret as a URL path prefix, no cross-origin access, `Host` check. Done when a request without the secret gets `404`.
- [ ] **WP-13 Non-blocking I/O (D10).** Done when no synchronous command or handler does file work, uploads are streamed to disk, and the library view is not cloned per request.
- [ ] **WP-14 Learner state resume (D11).** Done when state stored by the player is present in the next rendered player page.
- [ ] **WP-15 Localization and manifest cleanup (D12, D13).** Editor language packs for at least `en` and `de`, a mechanism for localized core strings and metadata/copyright semantics. The German core strings themselves are open (Q5); the fetched core assets contain no language files.
- [ ] **WP-16 Library upload and local install (D16, D17).** `POST /h5p/ajax/{sid}?action=library-upload`, install into the writable user overlay with an atomic directory rename, extraction limits. `addTo.editor` / `addTo.player` support waits until a library that needs it exists, since only user-installed libraries can; WP-16 records what such a library asks for.
- Tests are part of each work package, not a separate item.

### Phase 2 — Native macOS Desktop UX & Multi-Window (`crates/app-tauri` + `ui/`)
- [ ] **WP-20 Reliable dirty tracking (D7).** Rule: a false "dirty" costs one extra prompt, a false "clean" loses work. The authoritative check compares the editor's current content with the last saved content.
- [ ] **WP-21 Unsaved-changes guard and session lifecycle (D8, D15).** Intercept window close and app quit; **Save / Don't Save / Cancel** dialog; wait for an in-flight save before the work directory is removed. The same guard applies to New and Open.
- [ ] **WP-22 Multi-window document model (D14, D18).** One window per document, mapped through `HashMap<window_label, session_id>` on the Rust side. Menu actions go to the focused window only; the session is always looked up from the window label, never from a URL.
- [ ] **WP-23 Crash recovery.** Work directories move from the system temp folder to `<app data>/workspaces/<uuid>/` with a small `session.json`. Unsaved edits live in the editor's memory, so recovery also needs a periodic autosave of the editor content into the work directory (this was missing from the original plan). Orphaned dirty workspaces are offered for recovery at startup. Blocked on Q7.
- [ ] **WP-24 Settings persistence and macOS polish.** Library set, editor width, editor language and window bounds in `settings.json`; recent files, drag and drop of `.h5p`, resizable Split View divider, optional xAPI event inspector. The native edited-window dot has no API in `tauri 2.11.6` (Verified by searching the crate source) and would need native code; the `●` in the window title stays until the owner decides otherwise.

### Phase 3 — Core 1.28-Safe Exporter & CLI
- [ ] **WP-30 Exporter design.** `h5p-export-cli` (Node; SCORM 1.2 and stand-alone HTML; has tests and a `--core 1.28` mode) is the reference. Its output on our fixtures is the comparison target. Nothing else in Phase 3 starts before the owner accepts this design.
- [ ] **WP-31 HTML export** (single file and external assets), assembled in Rust without CSS minifiers that strip CSS nesting.
- [ ] **WP-32 SCORM 1.2 export** (`imsmanifest.xml`, SCORM API wrapper, xAPI-to-SCORM adapter). SCORM 2004 is open (Q3).
- [ ] **WP-33 CLI crate** sharing `h5p-core`: batch export, `.h5p` inspection/validation, library-set management.
- [ ] **WP-34 Export dialog in `ui/`:** format, mastery score, max width, rights/embed toggles.

### Phase 4 — Standalone Packaging & Cross-Platform Expansion
- [ ] **WP-40 Bundling.** Add the Tauri CLI, wire `bundle.resources` so `H5P Studio.app` / `.dmg` ships with read-only bundled libraries, measure the real app size, test the `.h5p` file association.
- [ ] **WP-41 macOS signing / notarization.** Ad-hoc signing for local installs; Developer ID signing and notarization for distribution (Q4).
- [ ] **WP-42 Cross-platform CI builds:** macOS `x86_64`, Windows (WebView2), Linux (WebKitGTK).
---

## 5. Open Questions for the Owner

- **Q1 Source of the `classic` library set.** `Lumi_v128/assets/h5p/libraries` has 144 folders; `tts/h5p_libraries/classic` has 73 entries. Where do the others come from, and may all of them be redistributed inside a bundled app? Blocks the last step of WP-02 and WP-40.
- **Q2 Test fixtures.** Four `.h5p` fixtures were found (all in `h5p-export-cli/test`): `H5P.GuessTheAnswer 1.5`, `H5P.Blanks 1.14`, `H5P.QuestionSet 1.20`, `H5P.SlideDeck 1.0`. None exist for Interactive Book, Course Presentation, Interactive Video, Column, Dialog Cards or Image Hotspots. Who provides them, and may fixtures (0.7–1.8 MB each) be committed to this repo? Blocks most of WP-05 and limits WP-04.
- **Q3 SCORM 2004.** The existing exporter produces SCORM 1.2 only. Is 2004 needed, or can it be dropped from Phase 3?
- **Q4 Distribution.** Is an Apple Developer ID available for signing and notarization, or is ad-hoc signing enough for now?
- **Q5 German core strings.** The player and metadata strings in `defaults.rs` are English. The fetched core assets contain no language files (Verified). As far as I remember, each host plugin (Moodle, WordPress) ships its own translations of these strings; this was not checked. Take them from one of those (check the licence), or write our own? Blocks the German part of WP-15.
- **Q6 Rust tooling on the development machine.** May `rustfmt` and `clippy` be installed, and how was Rust installed (there is no `rustup`)? Blocks WP-03.
- **Q7 One running copy of the app, or several?** Crash recovery (WP-23) has to tell a crashed session from a session of a second running copy.

## 6. Risks

- **R1 Loopback iframes inside the Tauri window are unproven.** The shell page is served from the Tauri origin and embeds `http://127.0.0.1:<port>` iframes. This has not run in WKWebView (D1). Check it first after WP-01. Fallback if WebKit blocks it: serve the shell UI from the `axum` server as well, so that everything shares one origin.
- **R2 How the per-launch secret travels.** Scripts, stylesheets and media requested by H5P cannot carry a custom header, and a cookie set for a cross-origin iframe may be blocked by WebKit. A URL path prefix avoids both problems, at the cost of touching every URL the server generates.
- **R3 Silent minor-version fallback.** When the exact library version is missing, `resolve` uses the highest minor of the same major. On save, `h5p.json` then lists the newer version while the parameters were written for the older one and no `upgrades.js` has run. Needs a decision per case: run the content upgrade, or refuse. Test with the `H5P.QuestionSet 1.20` fixture.
- **R4 Dirty tracking cannot be made exact from outside the editor.** H5P Editor has no change event. WP-20 therefore errs on the side of "dirty".
- **R5 App size.** About 81 MB of the app will be H5P assets. If size matters, the `classic` set (49 MB) is the lever.

## 7. Technical Notes for Continuation

- **Rust toolchain / MSRV:** `.cargo/config.toml` sets `resolver.incompatible-rust-versions = "fallback"` paired with `rust-version = "1.87"` so builds succeed on `rustc 1.87.0` as well as newer toolchains. `Cargo.lock` is committed. Locked versions of note: `tauri 2.11.6`, `wry 0.55.1`, `axum 0.8.9`, `zip 2.6.1`.
- **Standalone vs dev UI:** `crates/app-tauri/Cargo.toml` enables `default = ["custom-protocol"]` so `cargo run` embeds `ui/dist` directly. For live Vite HMR while editing `ui/`, run `npm --prefix ui run dev` alongside `cargo run -p h5p-studio-app --no-default-features`.
- **Tauri commands:** a command declared without `async` runs on the main thread. Anything that touches the file system must be an `async` command that uses `spawn_blocking`.
- **Capabilities:** `crates/app-tauri/capabilities/default.json` lists window labels explicitly. A window whose label is not listed has no IPC permissions.
- **H5P Editor 1.28 wire details already solved:**
  - `GET /h5p/ajax/{sid}?action=libraries` returns `language` and `defaultLanguage` as **raw JSON strings** (or `null`), because `h5peditor.js` calls `JSON.parse(libraryData.language).semantics`, while `translations` is a parsed map `{ [machineName]: libraryStrings }`.
  - `POST /h5p/ajax/{sid}?action=libraries` and `translations` accept both JSON and jQuery `application/x-www-form-urlencoded` (`libraries[]=...`).
  - `POST /h5p/ajax/{sid}?action=files` detects image dimensions via `imagesize` and returns `{ path: "images/...#tmp", mime, width, height }`.
  - `/view/editor/{sid}` and `/view/player/{sid}` are separated from `/h5p/editor/*` and `/h5p/core/*` to prevent route conflicts and keep `/h5p/*` clean.
  - `H5PEditor.Editor` calls its `iframeLoaded` callback with `this` set to the editor iframe's `contentWindow` (`h5peditor-editor.js` line 165). `editor_bridge.js` relies on this.
  - `editor.getContent()` returns `params` as a JSON **string** that contains `{ params, metadata }`.
