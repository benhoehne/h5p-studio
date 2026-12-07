# H5P Studio — Implementation Progress

- **Active Phase:** Phase 3 (`WP-30`–`WP-34`) & Phase 4 Bundling (`WP-40`) — **COMPLETED**
- **Active Work Package:** `WP-34` — Golden fixture comparison suite & native Rust batch CLI — **COMPLETED**
- **Branch:** `main` (all Phase 0.1, Phase 0.5 automated, Phase 1, Phase 2, Phase 3, and `WP-40` branches merged and pushed)
- **Target Scope:** Core engine (`h5p-core`), desktop shell (`app-tauri`), native Rust exporter + CLI (`h5p-export`), and self-contained v128-only macOS `.app`/`.dmg` complete. Remaining optional roadmap items: `WP-41` (Apple Developer ID signing/notarization) and `WP-42` (Windows/Linux CI).
- **Current Point in Implementation:** All 52 offline workspace tests + all real-asset/golden-export tests (`integration_v128`, `media_pruning`, `h5p-export::real_fixtures`) pass with zero warnings; fresh `.dmg` rebuilt with native SCORM 1.2 + Standalone HTML export.

---

## Owner Decisions (Finalized)

- **Q1 (Library sets for bundling):** Only `v128` (no `classic` set in bundled `.app`).
- **Q2 (Test fixtures):** Stay local (gitignored); generate simple synthetic test files in-repo as needed.
- **Q3 (SCORM version):** SCORM 1.2 + xAPI only (no SCORM 2004).
- **Q4 (macOS signing):** Ad-hoc signing for v0.1; Apple Developer ID available for later distribution.
- **Q5 (Localization strings):** Write our own clean strings; localize for **EN, DE, FR, ES**.
- **Q6 (Rust tooling):** `rustup`, `rustfmt`, and `clippy` installed on `1.87.0`.
- **Q7 (App instances):** Single running instance is OK.
- **v0.1 Scope:** Finish through end of Phase 2 (`WP-14`–`WP-16`, `WP-20`–`WP-24`).

---

## Roadmap Overview (`plan/plan.md` & `plan/guide.new.md`)

- [x] **Phase 0.1 — Make Phase 0 true**
  - [x] **WP-01** Fix the UI entry point (`D1`, `D19`) — *completed & manually verified*
  - [x] **WP-02** Self-contained assets, fixtures and honest tests (`D2`, `D3`) — *completed & verified*
  - [x] **WP-03** CI and observability (`D3`, `D20`) — *completed & CI green*
- [ ] **Phase 0.5 — Real-content verification**
  - [x] **WP-04** Automated protocol smoke tests — *completed (findings documented)*
  - [ ] **WP-05** Manual WKWebView checklist *(person)*
- [x] **Phase 1 — Core Engine Hardening (`crates/h5p-core`)**
  - [x] **WP-10** Save integrity (`D4`, `D5`, `D6`) — *completed, merged & pushed*
  - [x] **WP-11** Unused media pruning on save — *completed, merged & pushed*
  - [x] **WP-12** Server lockdown (`D9`) — *completed, merged & pushed*
  - [x] **WP-13** Non-blocking I/O (`D10`) — *completed, merged & pushed*
  - [x] **WP-14** Learner state resume (`D11`) — *completed, verified in app, merged & pushed*
  - [x] **WP-15** Localization (EN/DE/FR/ES) and manifest cleanup (`D12`, `D13`) — *completed, merged & pushed*
  - [x] **WP-16** Library upload and local install (`D16`, `D17`) — *completed, merged & pushed*
- [x] **Phase 2 — Native macOS Desktop UX & Multi-Window**
  - [x] **WP-20** Reliable dirty tracking (`D7`) — *completed, merged & pushed*
  - [x] **WP-21** Unsaved-changes guard and session lifecycle (`D8`, `D15`) — *completed, merged & pushed*
  - [x] **WP-22** Multi-window document model (`D14`, `D18`) — *completed, merged & pushed*
  - [x] **WP-23** Crash recovery — *completed, merged & pushed*
  - [x] **WP-24** Settings persistence and macOS polish (`24a`–`24f` + v128-only UI) — *completed, merged & pushed*
- [x] **Phase 3 — Core 1.28-Safe Exporter & CLI (`crates/h5p-export`)**
  - [x] **WP-30** Exporter design (`docs/exporter-design.md`) — *completed, approved, merged & pushed*
  - [x] **WP-31** Core HTML bundler, nesting-safe CSS inliner & WCAG brand CSS — *completed, merged & pushed*
  - [x] **WP-32** SCORM 1.2 packager, XSD-valid `imsmanifest.xml`, & clean-room SCORM 1.2 adaptor — *completed, merged & pushed*
  - [x] **WP-33** Desktop Export dialog & `File > Export` integration — *completed, merged & pushed*
  - [x] **WP-34** Golden fixture export suite (4 real fixtures + `xmllint` XSD) & native `h5p-export` CLI — *completed, merged & pushed*
- [x] **Phase 4 — Standalone Packaging & Cross-Platform Expansion**
  - [x] **WP-40** Self-contained `H5P Studio.app` + `.dmg` bundling — *completed, merged & pushed*
  - [ ] **WP-41** Apple Developer ID signing & notarization (optional, awaits Apple Developer ID cert)
  - [x] **WP-42** Cross-platform Windows & Linux builds, 3-OS CI matrix, and automated GitHub Releases (`v0.1.0`) — *completed & published*

---

## Current Work Package: WP-01 — Fix the UI entry point (`D1`, `D19`)

**Goal:** Ensure the code in `ui/src/main.ts` executes when the window opens, add a bundle sanity check to prevent regression, and fix documentation drift in `README.md`.

### Checklist

- [x] **Step 0:** Inspect `plan/plan.md` and `plan/guide.new.md`, create branch `wp-01-fix-ui-entry-point`, and start `progress.md`.
- [x] **Step 1:** Fix `setViewMode` closing lines in `ui/src/main.ts` (move lines 303–307 directly after line 128; remove trailing blank line).
- [x] **Step 2:** Create `ui/scripts/check-bundle.mjs` and wire it into `ui/package.json` `build` script.
- [x] **Step 3:** Prove the bundle check catches `D1` by temporarily stashing `ui/src/main.ts`, verifying `npm --prefix ui run build` fails with `UI bundle lacks`, then popping the stash and verifying the build passes.
- [x] **Step 4:** Update `README.md` (`libraries-classic` → `libraries`, and `~15 KB` → measured JS/CSS bundle sizes).
- [x] **Step 5:** Run full verification checks (`npm --prefix ui run build`, `grep -c bootstrap_app ui/dist/assets/*.js`, `cargo build --workspace`, `cargo build --release -p h5p-studio-app`, `cargo test -p h5p-core`).
- [x] **Step 6 (Needs a person):** Manual WKWebView launch and verification checklist (R1 cleared; editor & preview confirmed working after `H5PEditor.getAjaxUrl` fix).

---

## Current Work Package: WP-02 — Self-contained assets, fixtures and honest tests (`D2`, `D3`)

**Goal:** A fresh clone can populate its H5P assets using scripts in this repository, engine tests run offline on a committed synthetic library set, and real-asset tests fail honestly when assets/fixtures are missing.

### Checklist

- [x] **Step 1:** Copy `fetch-h5p-core.sh` and `sync-libraries-v128.sh` from `Lumi_v128/scripts/` into `scripts/` (executable).
- [x] **Step 2:** Add stopgap `scripts/sync-libraries-classic.sh` (copies `<path>/libraries` into `assets/h5p/libraries`, default `../Lumi_v128/assets/h5p`).
- [x] **Step 3:** Add `scripts/sync-fixtures.sh` (copies the 4 `.h5p` fixtures into `tests/fixtures/`) and add `tests/fixtures/` to `.gitignore`.
- [x] **Step 4:** Run all four scripts and record resulting folder sizes and library counts.
- [x] **Step 5:** Remove `../Lumi_v128/assets/h5p` candidates from `crates/h5p-core/src/manifest.rs`.
- [x] **Step 6:** Create committed synthetic library set under `crates/h5p-core/tests/data/`.
- [x] **Step 7:** Add synthetic test helper (`WorkspaceManager` + temp `.h5p` builder using `zip`).
- [x] **Step 8:** Add offline synthetic engine tests (scan counts, layer precedence, version resolution/fallback, dependency ordering, zip-slip `UnsafeArchivePath`, create/apply/save/re-open round-trip).
- [x] **Step 9:** Update `crates/h5p-core/tests/integration_v128.rs` to locate assets/fixtures via `H5P_STUDIO_ASSETS_DIR` or `env!("CARGO_MANIFEST_DIR")`, mark `#[ignore = "..."]`, and `panic!` on missing paths.
- [x] **Step 10:** Update Quick Start in `README.md`.
- [x] **Step 11:** Run all WP-02 "Done when" and section 1.5 verification checks.

---

## Current Work Package: WP-03 — CI and observability (`D3`, `D20`)

**Goal:** Every push is formatted, linted, built, and tested automatically in GitHub Actions, HTTP error responses are logged at `warn`, and JS errors from player/editor iframes are forwarded to the Rust log.

### Checklist

- [x] **Step 1:** Resolve Q6 (`rustup 1.29.3`, `rustfmt 1.8.0-stable`, `clippy 0.1.87` verified on `rustc 1.87.0`; GitHub Actions enabled).
- [x] **Step 2:** Standalone formatting-only commit (`cargo fmt --all` → `d974817`).
- [x] **Step 3:** Run `cargo clippy --workspace --all-targets -- -D warnings` and apply mechanical fixes (`libraries.rs`, `app-tauri/src/main.rs`).
- [x] **Step 4:** Add `.github/workflows/ci.yml` targeting Apple Silicon macOS runner (`macos-latest`, updated from retired `macos-14`).
- [x] **Step 5:** Enable `tower-http` `trace` feature and add `TraceLayer::new_for_http()` (`debug`) + `warn` logging with method/path for status >= 400.
- [x] **Step 6:** Add `POST /h5p/client-log/{session_id}` (8 KB limit, `tracing::warn!`, `204`) and inline JS error reporters for player, editor host, and editor inner iframe (`editor_bridge.js`).
- [x] **Step 7:** Add automated tests (204 on valid log, >8 KB rejection, reporter script present in player & editor pages) and run full verification suite.
- [x] **Step 8 (Needs a person):** Pushed `wp-03-ci-and-observability` to GitHub Actions — CI workflow passed green on `macos-latest` (noted Node.js 20 deprecation warning on `actions/checkout@v4` & `actions/setup-node@v4`).

---

## Current Work Package: WP-04 — Automated protocol smoke tests

**Goal:** Verify programmatically, for all 4 fixtures × both library sets (`V128` and `Classic`), that every URL served to H5P returns HTTP `200`, `content-type-cache` and `libraries` AJAX work, round-trip save preserves content/media/dependencies, and byte-range requests return HTTP `206`.

### Checklist

- [x] **Step 1:** Inspect the 4 fixtures in `tests/fixtures/` (`TEST_M01_Guess_1.h5p`, `TEST_M01_FillBlanks.h5p`, `TEST_M01_Quiz.h5p`, `TEST_M01_SlideDeck.h5p`).
- [x] **Step 2:** Create `crates/h5p-core/tests/smoke_real_packages.rs` (all tests `#[ignore]`, calling `build_router(ws)` via `tower::ServiceExt::oneshot`).
- [x] **Step 3:** Implement full fixture × library-set protocol verification (open, player URLs, editor URLs, `content-type-cache`, `action=libraries` + asset URLs, save/re-open comparison) plus the `Range: bytes=0-99` → `206` test.
- [x] **Step 4:** Run `cargo test -p h5p-core -- --include-ignored --nocapture`, record the full fixture × library-set results table and `H5P.QuestionSet 1.20` (R3) findings without modifying server code.
- [x] **Step 5:** Run full section 1.5 verification (`npm --prefix ui run build`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo test -p h5p-core`).

---

## Current Work Package: WP-10 — Save integrity (`D4`, `D5`, `D6`)

**Goal:** A save writes every file and library the content references, or fails with a clear error naming what is missing/unreadable while leaving any previous file on disk byte-identical.

### Checklist

- [x] **Step 1:** `add_dir_to_zip` (`package.rs`): propagate `WalkDir` errors as `H5pError::SaveFailed` containing the path; comment dotfile skip rule; track written entry count.
- [x] **Step 2:** `promote_tmp_files` (`session.rs`): fail with `H5pError::SaveFailed("Uploaded file is missing: <path>")` if `#tmp` exists neither in `tmp/` nor `content/`; fail on `..` paths too.
- [x] **Step 3:** `find_libraries_in_params` (`package.rs`): only treat an object as a library reference when it has both string `library` and a `params` key.
- [x] **Step 4:** `LibraryStore::collect_dependencies` (`libraries.rs`): return `(Vec<InstalledLibrary>, Vec<LibraryId>)`; `save_session` fails with `H5pError::LibraryNotFound` listing all missing ids; `render_player`, `handle_get_library`, and `apply_editor_state` log each missing id with `tracing::warn!`.
- [x] **Step 5:** `write_h5p_package_atomic` (`package.rs`): before `rename`, re-open temp archive with `ZipArchive`, verify `h5p.json`, `content/content.json`, and entry count == written count; remove temp file on mismatch.
- [x] **Step 6:** `write_h5p_package_atomic` (`package.rs`): sync parent directory after successful `rename` (`#[cfg(unix)]`); remove temp file if `rename` fails.
- [x] **Step 7:** Add synthetic save-integrity tests (missing `#tmp` upload + target untouched, missing library + target untouched, `library` without `params` allowed, target is existing directory + no `.tmp` left behind, Unix `000` unreadable file fails save) and verify against all real fixtures.

---

## Current Work Package: WP-11 — Unused media pruning on save

**Goal:** Leave unreferenced media files under `content/` out of the saved `.h5p` archive (without deleting them from the session's work directory), using a conservative string-containment rule.

### Checklist

- [x] **Step 1:** Add conservative content-file selection helper in `crates/h5p-core/src/package.rs` (collect all strings in `content.json`, keep `content.json`, keep top-level files directly in `content/`, keep subfolder files whose relative path occurs in any collected string).
- [x] **Step 2:** Wire the filter into `write_h5p_package_atomic` / `save_session` without deleting any files from the session work folder.
- [x] **Step 3:** Log one `tracing::info!` line per save with the count and paths of pruned files.
- [x] **Step 4:** Add synthetic tests (referenced image kept; deleted reference omitted from archive while kept in work dir; HTML-embedded path kept; top-level `content/` file kept).
- [x] **Step 5:** Add `#[ignore]` real-fixture test verifying zero files are left out when saving each fixture unchanged, and report before/after file counts per fixture.

---

## Current Work Package: WP-12 — Server lockdown (`D9`)

**Goal:** Lock down the embedded loopback server with a per-launch URL path secret, strict `Host` check, no `CorsLayer`, Tauri IPC for learner-state reset, and `postMessage` `ev.source` validation.

### Checklist

- [x] **Step 1:** Generate 32-hex-char per-launch secret via `Uuid::new_v4().simple().to_string()` at server start.
- [x] **Step 2:** Mount the entire router (including `/health`) under `/<secret>` and update `ServerHandle::base_url` to `http://127.0.0.1:<port>/<secret>`.
- [x] **Step 3:** Add `url_prefix` helper to `AppState` and prefix every URL emitted by `render.rs`, `ajax.rs`, and `editor_bridge.js`.
- [x] **Step 4:** Remove `CorsLayer` and `tower-http` `cors` feature; replace `DELETE` fetch in `ui/src/main.ts` with `reset_learner_state` Tauri command.
- [x] **Step 5:** Add `Host` header check middleware returning `404` unless `Host == 127.0.0.1:<port>`.
- [x] **Step 6:** Tighten `postMessage` listeners in `ui/src/main.ts` (`ev.source !== $frameEditor.contentWindow`) and `editor_bridge.js` (`ev.source !== window.parent`).
- [x] **Step 7:** Add lockdown tests (no prefix 404, wrong prefix 404, right prefix 200, wrong Host 404, every URL in player/editor prefixed, no `access-control-allow-origin` header) and verify all tests.

---

## Current Work Package: WP-13 — Non-blocking I/O (`D10`)

**Goal:** Ensure opening/creating/preview-syncing packages and uploading large files never block the main thread or async runtime, and serving library files never clones the library index.

### Checklist

- [x] **Step 1:** Make `bootstrap_app`, `new_document`, and `apply_preview_state` `async` using `tauri::async_runtime::spawn_blocking` (`open_document` and `open_document_dialog` already do).
- [x] **Step 2:** Stream multipart uploads chunk-by-chunk (`field.chunk().await` + `tokio::fs::File`) in `ajax_post.rs` and read image dimensions from disk (`imagesize::size`).
- [x] **Step 3:** Offload `read_semantics`, `read_language_raw`, `list_languages`, and `has_file` reads in AJAX handlers to `tokio::task::spawn_blocking`.
- [x] **Step 4:** Precompute `Arc<HashMap<LibraryId, InstalledLibrary>>` views in `LibraryStore` and cache per-session `library_view` in `DocumentSession` (rebuilt only on `set_library_set`).
- [x] **Step 5:** Add tests: 20 concurrent library file requests returning `200`, 50 MB streaming upload length check, shared `Arc` view check, and verify all existing tests + `grep` checks.

---

## Current Work Package: WP-14 — Learner state resume (`D11`)

**Goal:** Enable H5P player user-data persistence within a session so learner answers survive "Refresh Preview", clear on "Reset Learner State" or content param edits, and stay strictly in memory (never written to `.h5p`).

### Checklist

- [x] **Step 1:** Add `"user": { "name": "H5P Studio", "mail": "studio@localhost" }` to `H5PIntegration` in `render_player`.
- [x] **Step 2:** Update `DocumentSession::user_data` and `set_user_data` to store `{ data, preload }` and remove entry when `data == "0"`.
- [x] **Step 3:** Update `get_user_data` to return boolean `false` when nothing is stored.
- [x] **Step 4:** Build `contentUserData` array in `render_player` from stored preloaded entries (falling back to `[{ "state": "{}" }]` when empty).
- [x] **Step 5:** Clear `user_data` in `apply_editor_state` whenever new params differ from old params.
- [x] **Step 6:** Add router-level tests (post state -> present in player page; post `data=0` -> empty state again; read empty -> `"data": false`; changing params clears state) and run full verification.

---

## Current Work Package: WP-15 — Localization (EN/DE/FR/ES) and manifest cleanup (`D12`, `D13`)

**Goal:** Resolve editor language files dynamically from `?lang=` (`<lang>.js` -> base `<lang>.js` -> `en.js`), make `core-1.28.toml` the single source for core/editor scripts, and provide clean EN/DE/FR/ES core & semantics translations with `assets/h5p/l10n/<lang>.json` override support.

### Checklist

- [x] **Step 1:** Clean up `assets/h5p/core-1.28.toml` (remove `language/en.js` from `editor_scripts`; remove `scripts/h5peditor-init.js` from `editor_host_scripts` with comment).
- [x] **Step 2:** Implement dynamic language file resolution and manifest-driven `editor_host_scripts` in `crates/h5p-core/src/server/render.rs`.
- [x] **Step 3:** Add clean EN/DE/FR/ES core & semantics translations (`crates/h5p-core/src/l10n/{de,fr,es}.json`) and `assets/h5p/l10n/<lang>.json` disk-override loader in `crates/h5p-core/src/defaults.rs`.
- [x] **Step 4:** Pass `&lang=${encodeURIComponent(navigator.language)}` from `ui/src/main.ts` to editor and player URLs.
- [x] **Step 5:** Update `manifest_loads_core_128`, add `crates/h5p-core/tests/localization.rs`, verify `grep -n 'language/en.js\|h5peditor-editor.js' crates/h5p-core/src` is empty, and run full verification.

---

## Current Work Package: WP-16 — Library upload and local install (`D16`, `D17`)

**Goal:** Support uploading `.h5p` packages via `action=library-upload` to install new/newer libraries atomically into the user overlay, enforce archive extraction limits, and provide clear offline errors for `library-install` and `get-content`.

### Checklist

- [x] **Step 1:** Enforce archive extraction limits (`MAX_ARCHIVE_ENTRIES = 20_000`, `MAX_ARCHIVE_FILE_BYTES = 1 GiB`, `MAX_ARCHIVE_TOTAL_BYTES = 2 GiB`) in `package.rs` (both header and streamed byte count).
- [x] **Step 2:** Implement validated atomic library installation into `user_libraries_dir` (`<machineName>-<major>.<minor>` name match, patch version check, `.tmp` -> atomic rename, `addTo` warning log).
- [x] **Step 3:** Make `WorkspaceManager`'s library store replaceable (`RwLock<Arc<LibraryStore>>`) with `rescan_libraries()` updating open sessions.
- [x] **Step 4:** Wire `POST ?action=library-upload` (streaming multipart `h5p`, copying media into session `content/`, installing libraries, returning `{ success: true, data: { h5p, content, contentTypes } }`), multipart `action=filter`, and clear offline errors for `library-install` / `get-content`.
- [x] **Step 5:** Add tests (`tests/library_upload.rs`) covering new library install + cache visibility, extraction limit rejection, folder-name mismatch rejection, interrupted install cleanup, and offline Hub responses.

---

## Current Work Package: WP-20 — Reliable dirty tracking (`D7`)

**Goal:** Authoritatively detect unsaved changes by snapshotting `{ library, params, metadata }` from the editor without validation side effects, erring on the side of "dirty" when in doubt.

### Checklist

- [x] **Step 1:** Verify `editor.getParams(true)` / `selector.getParams()` in `h5peditor-editor.js` and `h5peditor-library-selector.js` for visual side effects (validation marks). *(Confirmed: `getParams()` calls `.validate()` which renders red error boxes; avoided by reading `form.params`, `form.metadata`, and live DOM inputs directly.)*
- [x] **Step 2:** Add `h5p-request-snapshot` / `h5p-snapshot-response` message pair in `editor_bridge.js` returning `JSON.stringify({ library, params, metadata, liveFields })` + timing (`durationMs`).
- [x] **Step 3:** Implement baseline settling (every 500 ms until 2 consecutive identical snapshots, max 10 tries), authoritative `isDirty()` (5 s timeout -> dirty), fast `input`/`change` dirty hint + 3 s focused polling updating both directions, and baseline reset on Save.
- [x] **Step 4:** Use `isDirty()` in `doNew` and `doOpenDialog`, verify builds & tests.

---

## Current Work Package: WP-21 — Unsaved-changes guard and session lifecycle (`D8`, `D15`)

**Goal:** Intercept window close, app quit, New, and Open with a native Save / Don't Save / Cancel dialog, serialize session closing behind `save_lock`, and make `bootstrap_app` idempotent per window label.

### Checklist

- [x] **Step 1:** Make `WorkspaceManager::close_session` `async` and acquire `save_lock` before removing the session.
- [x] **Step 2:** Add `confirm_unsaved(window, title)` native dialog command (`Save` / `Don't Save` / `Cancel`) and `close_window(window)` command.
- [x] **Step 3:** Add per-window session map (`HashMap<String, String>`) in `StudioState` so `bootstrap_app` returns the existing session on reload (`D15`).
- [x] **Step 4:** Intercept `WindowEvent::CloseRequested` and `RunEvent::ExitRequested` (plus custom `app_quit` menu item `CmdOrCtrl+Q` so quit reliably goes through the guard).
- [x] **Step 5:** Implement `guardUnsaved()` in `ui/src/main.ts`, wire it into `doNew`, `doOpenDialog`, `doOpenPath`, and `close-requested`, and remove all `window.confirm` calls.
- [x] **Step 6:** Add Rust unit/integration tests for `close_session` waiting on `save_lock` and idempotent window-session lookup; verify `grep -n 'window.confirm' ui/src` is empty.

---

## Current Work Package: WP-22 — Multi-window document model (`D14`, `D18`)

**Goal:** Each open `.h5p` gets its own window; window->session ownership lives solely in Rust; menu events target only the focused window; Finder multi-file opens work on both cold start and warm start.

### Checklist

- [x] **Step 1:** Update `crates/app-tauri/capabilities/default.json` `windows` to `["main", "doc-*"]`.
- [x] **Step 2:** Make `window.label() -> session_id` the single source of truth for all document commands (`apply_preview_state`, `save_document`, `save_document_as_dialog`, `switch_library_set`, `set_dirty`, `reset_learner_state`); remove `session_id`/`previous_session_id` command args from Rust and UI.
- [x] **Step 3:** Add pure, testable `choose_open_target(windows, asking_label, target_path) -> OpenTarget` (`Focus(label)` / `Reuse(label)` / `NewWindow`) and `WebviewWindowBuilder` helper for `doc-<counter>` windows.
- [x] **Step 4:** Route document menu actions via `emit_to` to only the focused window; handle New, Open, and Quit directly in Rust.
- [x] **Step 5:** Replace single `initial_file` & `open-file-path` event with a `pending_open_files: VecDeque<PathBuf>` queue drained on `bootstrap_app` and `RunEvent::Opened`.
- [x] **Step 6:** Add unit tests for `choose_open_target` (all 3 cases) and multi-path cold-start queue; verify `grep -n 'sessionId\|previousSessionId' ui/src/main.ts` shows no command args.

---

## Current Work Package: WP-23 — Crash recovery

**Goal:** Persist active session workspaces under `<app data>/workspaces/<uuid>/` with atomic `session.json` metadata, autosave dirty editor state every 30 s, enforce single-instance startup (Q7), prune clean/corrupt orphaned folders, and offer native Recover/Discard dialogs for crashed dirty documents on startup.

### Checklist

- [x] **Step 1:** Add `tauri-plugin-single-instance` (Q7) and persistent `workspaces_root` support in `WorkspaceManager` (`with_workspaces_root` + default temp root for existing tests) where session dirs are deleted only on explicit `close_session`.
- [x] **Step 2:** Write `<work_dir>/session.json` atomically (`tmp` -> `rename`) on open, dirty flip, `apply_editor_state`, and save.
- [x] **Step 3:** Implement `scan_and_prune_recoverable()` (keeps dirty orphans, removes clean/corrupt orphans), `recover_session(id)` (reopens folder marked dirty with original `source_path`), and `discard_recoverable(id)`.
- [x] **Step 4:** Add Tauri commands `list_recoverable`, `recover_document`, `discard_recoverable`, and `confirm_recover`; wire startup recovery prompt and 30 s dirty autosave (`AUTOSAVE_INTERVAL_MS = 30_000`) in `ui/src/main.ts` (without refreshing preview frame).
- [x] **Step 5:** Add Rust tests (`tests/crash_recovery.rs`) covering crash -> recover `content.json` + `source_path` + `dirty`, explicit close leaves no folder, and folder without `session.json` is pruned on startup.

---

## Current Work Package: WP-24 — Settings persistence and macOS polish (`24a`–`24e`)

**Goal:** Persist user settings & window geometry in `<app data>/settings.json`, provide File > Open Recent (up to 10 existing `.h5p` files), support drag-and-drop `.h5p` onto windows, and add a draggable split-view divider. (`24f` optional xAPI inspector noted for owner review.)

### Checklist

- [x] **24a Settings file:** Atomic `<app data>/settings.json` (`library_set`, `editor_width`, `editor_language`, `window_bounds`, `recent_files`, `split_ratio`); unreadable file renamed to `settings.json.bad` and defaults used; round-trip & corrupt-file tests.
- [x] **24b Window size and position:** Persist window bounds on close and restore on window creation/startup.
- [x] **24c Recent files:** Track up to 10 paths in `settings.json`, rebuild File > Open Recent submenu dropping missing paths, wire clicks to `open_path_in_app` + Clear Menu.
- [x] **24d Drag and drop:** Handle Tauri 2 `WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. })` to open dropped `.h5p` files through `open_path_in_app`.
- [x] **24e Split view divider:** Add draggable divider between editor and preview panes in CSS + TypeScript (with pointer capture, iframe pointer-events shield during drag, and `splitRatio` persistence).
- [x] **24f xAPI inspector + v128-only cleanup:** Forwarded `H5P.externalDispatcher` `xAPI` events from `render_player` via `postMessage`, added collapsible `#xapi-panel` inspector in Preview/Split view, removed the `Libraries` switcher from UI and locked `app-tauri` to `v128`, and updated `H5pAssetPaths::discover` + `LibraryStore::scan` to succeed when only `libraries-v128/` is bundled.

---

## Current Work Package: WP-40 — Self-contained `H5P Studio.app` and `.dmg` bundling

**Goal:** Produce a self-contained macOS `H5P Studio.app` and `.dmg` bundling only `v128` runtime assets (`core/`, `editor/`, `libraries-v128/`, `core-1.28.toml`) with full macOS icons, documented build command, and standalone launch verification.

### Checklist

- [x] **Step 1:** Add `@tauri-apps/cli` (v2) to `devDependencies` in `ui/package.json`.
- [x] **Step 2:** Verify working directory & `beforeBuildCommand` for Tauri CLI (`crates/app-tauri/tauri.conf.json` uses `npm --prefix ../ui run build`) and document the exact build command in `README.md`.
- [x] **Step 3:** Configure `bundle.resources` to bundle only `v128` assets (`core/`, `editor/`, `libraries-v128/`, `core-1.28.toml` — no `libraries/` classic).
- [x] **Step 4:** Generate full macOS `.icns` + PNG icon set into `crates/app-tauri/icons/` and wire `bundle.icon`.
- [x] **Step 5:** Build `.app` (41.52 MiB) and `.dmg` (14.08 MiB), verify `Contents/Resources/assets/h5p/core/js/h5p.js` (and absence of classic `libraries/`), and confirm standalone startup with `H5P_STUDIO_ASSETS_DIR` unset and repo `assets/` renamed.

---

## Current Work Package: WP-30 — Exporter design (`docs/exporter-design.md`, no code)

**Goal:** Inspect `/Volumes/LUCARIO/Github/h5p-export-cli`, run its existing build on copies of the 4 fixtures into a temp folder (read-only against that repo), and write `docs/exporter-design.md` with clear evidence tags (`[read from code]`, `[observed in reference output]`, `[assumed]`) and a proposed `WP-31`–`WP-34` breakdown.

### Checklist

- [x] **Step 1:** Read `README.md`, `src/exporter.ts`, `src/core.ts`, `src/brand.ts`, `src/templates/`, and `vendor/` in `/Volumes/LUCARIO/Github/h5p-export-cli`.
- [x] **Step 2:** Produce reference output into a temp folder using `node build/src/cli.js --input <copy of 4 fixtures> --output <temp> --format both --core 1.28` (all 4 fixtures exported cleanly; no writes into `h5p-export-cli`).
- [x] **Step 3:** Write `/Volumes/LUCARIO/Github/h5p-studio/docs/exporter-design.md` covering output layouts, CSS nesting preservation, SCORM/xAPI wrapper provenance & licenses, options (now vs later), structural comparison test strategy, unknowns, and `WP-31`–`WP-34` plan.

---

## Progress Log

- **Step 0 (Completed):** Reviewed `plan/plan.md`, `plan/guide.new.md`, `ui/src/main.ts`, `ui/package.json`, and `README.md`. Confirmed `D1` (`setViewMode` body unclosed at line 128, closing lines at 303–307) and `D19` (`README.md` references `libraries-classic` and `~15 KB`). Created branch `wp-01-fix-ui-entry-point` and initialized `progress.md`.
- **Step 1 (Completed):** Moved the closing lines of `setViewMode` from the bottom of `ui/src/main.ts` (lines 303–307) to right after line 128 and deleted the leftover blank line at EOF.
- **Step 2 (Completed):** Created `ui/scripts/check-bundle.mjs` verifying `bootstrap_app`, `save_document`, and `menu-action` are present in `ui/dist/assets/*.js`, and updated `ui/package.json` `"build"` script to run it after `tsc --noEmit && vite build`.
- **Step 3 (Completed):** Stashed `ui/src/main.ts` and confirmed `npm --prefix ui run build` failed (exit code 1) with `UI bundle lacks: bootstrap_app, save_document, menu-action` (JS 2.93 kB). Popped stash and confirmed `npm --prefix ui run build` passed (exit code 0), `grep -c bootstrap_app ui/dist/assets/*.js` printed `1`, with bundle sizes `21.39 kB` JS (`21,387` B, gzip `6.07 kB`) and `2.61 kB` CSS (`2,609` B, gzip `0.89 kB`).
- **Step 4 (Completed):** Updated `README.md` replacing `libraries-classic` with `libraries` and `~15 KB` with `21.39 kB JS + 2.61 kB CSS`.
- **Step 5 (Completed):** Ran full verification suite with zero warnings:
  - `npm --prefix ui run build` → passed (`dist/assets/index-n-Taqkva.js` 21.39 kB / gzip 6.07 kB; `dist/assets/index-CfodXapZ.css` 2.61 kB / gzip 0.89 kB)
  - `grep -c bootstrap_app ui/dist/assets/*.js` → `1`
  - `cargo build --workspace` → finished cleanly (`dev` profile)
  - `cargo build --release -p h5p-studio-app` → finished cleanly (`release` profile, binary `13,822,864` bytes)
  - `cargo test -p h5p-core` → 3 passed, 0 failed (`library_id_parses_both_formats`, `manifest_loads_core_128`, `round_trip_real_v128_package_and_http_routes`)
- **Step 6a (Manual test feedback & Editor load fix):**
  - Manual launch with `/Volumes/LUCARIO/Github/h5p-studio/test_files/ISC3_SC_M01_Quiz.h5p` (`H5P.QuestionSet 1.21`) confirmed **Preview works** (clearing risk `R1`: loopback iframes load in WKWebView), while the **Editor stayed stuck on "loading"**.
  - Root cause: `render.rs` omits `h5peditor-init.js` and `editor_bridge.js` never defined `H5PEditor.getAjaxUrl`, so `h5peditor-editor.js:194` threw `TypeError` before fetching `content-type-cache` / library semantics.
  - Secondary bug found while tracing editor load: `ajax.rs` stripped the outer `{ "libraryStrings": ... }` wrapper from `translations`, whereas `H5PEditor.t()` (`h5peditor-editor.js:627`) reads `ns.language[library].libraryStrings[key]`.
  - Fixed `crates/h5p-core/src/server/editor_bridge.js` (defined `H5PEditor.getAjaxUrl`) and `crates/h5p-core/src/server/ajax.rs` (kept full parsed object with `libraryStrings`), added regression check in `crates/h5p-core/tests/integration_v128.rs`, and rebuilt (`npm --prefix ui run build`, `cargo build --workspace`, `cargo build --release -p h5p-studio-app`, `cargo test -p h5p-core` — all passed).
- **WP-01 Completed:** User confirmed the rebuilt release app works with `ISC3_SC_M01_Quiz.h5p`. Committed on `wp-01-fix-ui-entry-point` (`eb00d7d`), fast-forward merged locally into `main`, and created branch `wp-02-assets-fixtures-tests`.
- **WP-02 Steps 1–4 (Completed):** Added executable scripts `scripts/fetch-h5p-core.sh`, `scripts/sync-libraries-v128.sh`, `scripts/sync-libraries-classic.sh` (stopgap for Q1), and `scripts/sync-fixtures.sh`; added `tests/fixtures/` to `.gitignore`. Ran all four scripts:
  - `assets/h5p/core`: `2.0M` (Core `1.28.0`)
  - `assets/h5p/editor`: `11M` (Editor `moodle-1.28.2`)
  - `assets/h5p/libraries`: `49M` (`144` libraries)
  - `assets/h5p/libraries-v128`: `19M` (`71` libraries)
  - `tests/fixtures`: `4.3M` (`4` `.h5p` packages)
- **WP-02 Steps 5–10 (Completed):**
  - Removed hard-coded `../Lumi_v128/assets/h5p` discovery candidates from `crates/h5p-core/src/manifest.rs`.
  - Committed synthetic library set under `crates/h5p-core/tests/data/` (`Test.Main 1.0`/`1.1`, `Test.Dep 1.0`/`1.1`, `Test.Editor 1.0`, plus core/editor marker files).
  - Created `crates/h5p-core/tests/synthetic_engine.rs` with 6 offline engine tests (scan counts, 4-layer precedence, exact & fallback version resolution, dependency order, zip-slip `UnsafeArchivePath`, create/apply/save/re-open round-trip).
  - Updated `crates/h5p-core/tests/integration_v128.rs` to resolve assets/fixtures relative to `CARGO_MANIFEST_DIR` / `H5P_STUDIO_ASSETS_DIR`, marked `#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]`, and replaced early return with `panic!` naming the missing path.
  - Updated Quick Start in `README.md`.
- **WP-02 Step 11 (Completed):**
  - `grep -rn '/Volumes/' crates ui/src scripts` → empty (0 matches).
  - With `H5P_STUDIO_ASSETS_DIR` unset and `assets/h5p/libraries` moved away: `cargo test -p h5p-core` passed (8 passed, 1 ignored), and `cargo test -p h5p-core -- --ignored` failed honestly naming `assets/h5p/libraries`. Restored `assets/h5p/libraries`.
  - With assets in place and `H5P_STUDIO_ASSETS_DIR` unset: `npm --prefix ui run build`, `cargo build --workspace`, and `cargo test -p h5p-core -- --include-ignored` (9 passed, 0 failed) all passed with zero warnings.
- **WP-01 Carryover Manual Check & Defect Noted:**
  - Owner verified Split View, Save As, `Cmd+1`/`2`/`3`, and `window.confirm` all work as expected.
  - **Defect noted (outside WP-03 scope):** File → Open / Open… button opens the native modal and lets the user pick an `.h5p` file, but does not open it. Likely causes to investigate in a dedicated fix or WP-13/WP-21: `open_document_dialog` in `crates/app-tauri/src/commands.rs` uses `blocking_pick_file()` in an `async fn` and silently returns `Ok(None)` if `FilePath` is not `FilePath::Path(_)`, while `doOpenDialog()` in `ui/src/main.ts` has no `try/catch` (errors are swallowed silently).
- **WP-03 Steps 1–7 (Completed):**
  - Q6 resolved (`rustc 1.87.0`, `rustup 1.29.3`, `rustfmt 1.8.0-stable`, `clippy 0.1.87` verified); GitHub Actions enabled.
  - Created branch `wp-03-ci-and-observability` and committed standalone formatting-only diff (`cargo fmt --all` → `d974817`).
  - Fixed all 3 mechanical clippy warnings (`clippy::needless_lifetimes` in `crates/h5p-core/src/libraries.rs`; 2× `clippy::io_other_error` in `crates/app-tauri/src/main.rs`).
  - Added `.github/workflows/ci.yml` targeting `macos-latest` (Apple Silicon; switched from `macos-14` after GitHub Actions rejected `macos-14-arm64-us-xl`).
  - Enabled `tower-http` `trace` feature in `Cargo.toml`; added `TraceLayer::new_for_http()` (`debug` level) and `log_error_responses` middleware (`tracing::warn!` with method, path, status for >= 400).
  - Added `POST /h5p/client-log/{session_id}` (8 KB body limit, `tracing::warn!`, `204 No Content`) and inline JS `error` + `unhandledrejection` reporters in player page, editor host page, and editor inner iframe (`editor_bridge.js`).
  - Added offline tests `client_log_route_accepts_valid_and_rejects_oversized_payloads` and `player_and_editor_pages_include_client_error_reporter` in `crates/h5p-core/tests/synthetic_engine.rs`.
  - All checks passed: `npm --prefix ui run build`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo test -p h5p-core` (10 passed, 1 ignored), `cargo test -p h5p-core -- --include-ignored` (11 passed, 0 failed).
- **WP-03 Completed:** GitHub Actions CI passed green on `macos-latest` (`2305ae6`), merged locally into `main`, branched `wp-04-protocol-smoke-tests`.
- **WP-04 Steps 1–5 (Completed):**
  - Created `crates/h5p-core/tests/smoke_real_packages.rs` (9 `#[ignore]` tests: 4 fixtures × 2 library sets + `smoke_content_byte_range_returns_206`) using `build_router(ws)` + `tower::ServiceExt::oneshot`, without modifying any server code.
  - All HTTP checks passed 100% across all 8 combinations (0 missing/404 assets across player, editor, `content-type-cache`, and `action=libraries`), and `smoke_content_byte_range_returns_206` passed (`206 Partial Content`, `Content-Range: bytes 0-99/...`, 100-byte body).
  - Round-trip `content.json`, `content/` file lists, and `mainLibrary` matched 100% across all 8 combinations.
  - 5 of 8 combinations reported `preloadedDependencies` differences on save:
    - All 4 fixtures under `V128`: Core 1.28 overlay libraries with the same `(major, minor)` add `H5P.Components-1.0` and `jQuery.ui-1.10` (`SlideDeck` under `V128` also drops `H5P.FontIcons-1.0` and `H5P.JoubelUI-1.3`).
    - `TEST_M01_Quiz.h5p` (`Classic` & `V128`): drops `H5P.TrueFalse-1.8` (verified unused in `content/content.json`, which only references `H5P.MultiChoice 1.16`).
  - **R3 evidence (`H5P.QuestionSet 1.20` under `V128`):** Because `libraries/H5P.QuestionSet-1.20` and `libraries-v128/H5P.QuestionSet-1.21` coexist in the merged view, exact lookup resolved `H5P.QuestionSet 1.20` (no silent bump to `1.21`), and saved `preloadedDependencies` kept `H5P.QuestionSet-1.20` (while adding `H5P.Components-1.0` + `jQuery.ui-1.10` from `v128`-overridden shared `major.minor` dependencies and dropping unused `H5P.TrueFalse-1.8`).
  - Section 1.5 checks (`ui build`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, offline `cargo test -p h5p-core`) all passed with zero warnings.
- **Open-dialog Fix (`fix-open-dialog`):**
  - Merged `wp-04-protocol-smoke-tests` locally into `main` and created branch `fix-open-dialog`.
  - Updated `crates/app-tauri/src/commands.rs`: replaced `blocking_pick_file()` / `blocking_save_file()` with non-blocking `pick_file` / `save_file` + `tokio::sync::oneshot`, added `.set_parent(&window)`, switched to `FilePath::into_path()`, moved `open_h5p` into `spawn_blocking`, and added `tracing::info!` / `tracing::warn!` logging.
  - Updated `ui/src/main.ts`: added `try/catch` and status bar messages (`Opening…`, `Open canceled`, `Open failed: …`) to `doOpenDialog`, `doOpenPath`, and `doNew`.
  - Rebuilt UI (`21.67 kB` JS, `2.61 kB` CSS) and release binary (`target/release/h5p-studio-app`); `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, and `cargo test -p h5p-core` all passed with zero warnings.
  - Owner confirmed Open dialog works; merged `fix-open-dialog` into `main` and pushed (`73c3d4d`).
- **WP-10 Steps 1–7 (Completed):**
  - `crates/h5p-core/src/libraries.rs`: `LibraryStore::collect_dependencies` now returns `(Vec<InstalledLibrary>, Vec<LibraryId>)` with sorted, deduplicated unresolved ids.
  - `crates/h5p-core/src/package.rs`: `add_dir_to_zip` propagates `WalkDir` and `File::open` errors as `H5pError::SaveFailed` naming the path and returns written entry count; `find_libraries_in_params` requires both string `"library"` and `"params"` keys; `write_h5p_package_atomic` verifies the temp ZIP (`h5p.json`, `content/content.json`, entry count) before `rename`, cleans up `.tmp` on `rename` error, and syncs parent directory under `#[cfg(unix)]`.
  - `crates/h5p-core/src/session.rs`: `promote_tmp_files` fails on missing `#tmp` (neither in `tmp/` nor `content/`) and on `..` paths; `save_session` fails with `H5pError::LibraryNotFound` listing all missing libraries; `apply_editor_state` logs missing libraries via `tracing::warn!`.
  - `crates/h5p-core/src/server/{render.rs,ajax.rs}`: log missing libraries/dependencies via `tracing::warn!`.
  - `crates/h5p-core/tests/save_integrity.rs`: added 7 offline tests covering missing `#tmp` upload, already-promoted `#tmp` file, unsafe `..#tmp` path, missing library reference, `"library"` without `"params"`, save over existing directory (no `.tmp` left), and Unix `0o000` unreadable file.
  - All checks passed: `ui build`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo test -p h5p-core` (17 passed, 10 ignored), `integration_v128 --include-ignored` (3 passed), and all 4 real fixtures × 2 library sets saved cleanly in `smoke_real_packages`.
  - Merged `wp-10-save-integrity` into `main` and pushed (`88015bb`).
- **WP-11 Steps 1–5 (Completed):**
  - `crates/h5p-core/src/package.rs`: added `select_content_files_to_keep` (conservative string-containment rule preserving `content.json`, top-level `content/` files, and subfolder files referenced in any string value of `content.json`), filtered `add_dir_to_zip` (skipping empty pruned subdirs too, without deleting anything from `work_dir`), and logged `pruned_count` + `pruned_files` via `tracing::info!` on each save.
  - `crates/h5p-core/src/session.rs`: passed `content_json` into `write_h5p_package_atomic`.
  - `crates/h5p-core/tests/media_pruning.rs`: added 2 synthetic tests (kept/pruned/restored + HTML-embedded path) and 1 `#[ignore]` real-fixture test confirming 0 files pruned across all 4 fixtures (`TEST_M01_Guess_1`: 2→2, `TEST_M01_FillBlanks`: 2→2, `TEST_M01_Quiz`: 1→1, `TEST_M01_SlideDeck`: 7→7).
  - All checks passed: `ui build`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo test -p h5p-core` (19 passed, 11 ignored), `media_pruning --include-ignored` (3 passed), `integration_v128 --include-ignored` (3 passed).
  - Merged `wp-11-unused-media-pruning` into `main` and pushed (`2613d3d`).
- **WP-12 Steps 1–7 (Completed):**
  - `Cargo.toml` / `Cargo.lock`: removed `cors` feature from `tower-http`.
  - `crates/h5p-core/src/server/mod.rs`: generated 32-hex-char per-launch secret (`generate_server_secret`), mounted all routes (including `/health`) under `/<secret>`, exposed `ServerHandle::secret` & `base_url = http://127.0.0.1:<port>/<secret>`, removed `CorsLayer`, added `check_host` middleware returning `404` unless `Host == 127.0.0.1:<port>`, added `AppState::prefixed`.
  - `crates/h5p-core/src/server/{render.rs,ajax.rs,editor_bridge.js}`: prefixed every emitted URL with `state.url_prefix`, updated fallback client-log URL to `H5PIntegration.url + '/client-log/...'`, and added `ev.source !== window.parent` check in `editor_bridge.js`.
  - `crates/h5p-core/src/session.rs`, `crates/app-tauri/src/{commands.rs,main.rs}`, `ui/src/main.ts`: added `WorkspaceManager::reset_user_data` and Tauri command `reset_learner_state`, replaced cross-origin `DELETE` fetch in `ui/src/main.ts`, and added `ev.source !== $frameEditor.contentWindow` check.
  - `crates/h5p-core/tests/server_lockdown.rs`: added 3 offline tests (prefix/Host/no-CORS enforcement, every player/editor URL prefixed, live `start_server` TCP check); updated `synthetic_engine.rs`, `integration_v128.rs`, and `smoke_real_packages.rs` (also asserting every player/editor URL carries the secret prefix).
  - All checks passed: `ui build` (`21.77 kB` JS, `2.61 kB` CSS), `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo test -p h5p-core` (22 passed, 11 ignored), `integration_v128`, `media_pruning`, and prefixed `smoke_real_packages`.
  - Merged `wp-12-server-lockdown` into `main` and pushed (`2d7abec`).
- **WP-13 Steps 1–5 (Completed):**
  - `crates/app-tauri/src/commands.rs`: converted `bootstrap_app`, `new_document`, and `apply_preview_state` to `async` with `tauri::async_runtime::spawn_blocking`; only memory-only commands (`switch_library_set`, `set_dirty`, `reset_learner_state`) remain synchronous.
  - `crates/h5p-core/src/libraries.rs` & `crates/h5p-core/src/session.rs`: precomputed `classic_view` and `v128_view` as `Arc<HashMap<LibraryId, InstalledLibrary>>` inside `LibraryStore::scan`, added `prepared_view`, cached `library_view` per `DocumentSession` (rebuilt only on `set_library_set`), and updated all handlers to share `Arc::clone(&s.library_view)` with zero per-request cloning.
  - `crates/h5p-core/src/server/ajax_post.rs`: replaced `field.bytes().await` + `std::fs::write` with chunked `field.chunk().await` streaming into `tokio::fs::File`, reading image dimensions via `imagesize::size` in `spawn_blocking`; offloaded `translations` file reads to `spawn_blocking`.
  - `crates/h5p-core/src/server/ajax.rs`: offloaded `handle_content_type_cache` and `handle_get_library` file I/O (`has_file`, `read_semantics`, `read_language_raw`, `list_languages`) to `tokio::task::spawn_blocking`.
  - `crates/h5p-core/tests/non_blocking_io.rs`: added 3 offline tests (20 concurrent library file requests returning `200`, 50 MB streaming upload exact byte length check, shared `Arc::ptr_eq` prepared view check).
  - All checks passed: `grep -n 'field.bytes' crates/h5p-core/src` empty, `grep -n '^pub fn' crates/app-tauri/src/commands.rs` lists only memory-only commands, `ui build`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo test -p h5p-core` (25 passed, 11 ignored), `integration_v128`, `media_pruning`.
  - Merged `wp-13-non-blocking-io` into `main` and pushed (`cd67038`); recorded finalized owner decisions `Q1`–`Q7` and v0.1 target scope.
- **WP-14 Steps 1–6 (Completed):**
  - `crates/h5p-core/src/session.rs`: added `UserDataEntry { data, preload }`, keyed `DocumentSession::user_data` by `(sub_content_id, data_type)`, and cleared `user_data` in `apply_editor_state` when new params differ from old params.
  - `crates/h5p-core/src/server/ajax_post.rs`: updated `get_user_data` to return boolean `false` when absent, and `set_user_data` to parse `preload` and delete entries when `data == "0"`.
  - `crates/h5p-core/src/server/render.rs`: added `"user": { "name": "H5P Studio", "mail": "studio@localhost" }` and `build_content_user_data` to preload stored session state into `H5PIntegration.contents['cid-<id>'].contentUserData` (falling back to `[{ "state": "{}" }]`).
  - `crates/h5p-core/tests/learner_state.rs`: added router-level test covering empty read (`false`), `user` field, state post + player preload, preservation across identical params, clearing on edited params, and deletion via `data=0`.
  - All checks passed: `ui build`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo test -p h5p-core` (26 passed, 11 ignored), `integration_v128 --include-ignored` (3 passed).
  - Owner confirmed learner state resume & Reset Learner State work as expected; merged `wp-14-learner-state-resume` into `main` and pushed (`dcc18cb`).
- **WP-15 Steps 1–5 (Completed):**
  - `assets/h5p/core-1.28.toml`: removed `language/en.js` from `editor_scripts` and `scripts/h5peditor-init.js` from `editor_host_scripts` (documented replacement by `editor_bridge.js`).
  - `crates/h5p-core/src/l10n/{de,fr,es}.json` & `crates/h5p-core/src/defaults.rs`: added own clean EN/DE/FR/ES translations for `client`, `copyrightSemantics`, and `metadataSemantics` (preserving all H5P license/role option trees) plus `assets/h5p/l10n/<lang>.json` disk-override loader.
  - `crates/h5p-core/src/server/render.rs`: added `resolve_editor_language` (`<lang>.js` → base `<lang>.js` → `en.js`), inserted chosen language file right after `scripts/h5peditor.js`, loaded host scripts from `manifest.editor_host_scripts`, and passed localized core/semantics strings to both player and editor pages.
  - `ui/src/main.ts`: passed `&lang=${encodeURIComponent(navigator.language || 'en')}` to editor and player URLs.
  - `crates/h5p-core/tests/{integration_v128.rs,localization.rs}` & `tests/data/editor/language/`: updated manifest test and added offline tests for `de`, `de-AT`, `fr`, `es-MX`, `pt-BR`, `xx` fallback, and disk override `it.json`.
  - All checks passed: `grep -rn 'language/en.js\|h5peditor-editor.js' crates/h5p-core/src` empty, `ui build` (`21.88 kB` JS, `2.61 kB` CSS), `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo test -p h5p-core` (28 passed, 11 ignored), `integration_v128 --include-ignored` (3 passed).
  - Merged `wp-15-localization-and-manifest` into `main` and pushed (`30afb2b`).
- **WP-16 Steps 1–5 (Completed — Phase 1 Finished!):**
  - `crates/h5p-core/src/package.rs`: enforced `ExtractionLimits` (`MAX_ARCHIVE_ENTRIES = 20_000`, `MAX_ARCHIVE_FILE_BYTES = 1 GiB`, `MAX_ARCHIVE_TOTAL_BYTES = 2 GiB`) on both ZIP headers and streamed bytes; added `install_extracted_libraries` with folder-name validation, patch-version comparison, `addTo` warning log, and atomic `.tmp` -> rename into `user_libraries_dir`.
  - `crates/h5p-core/src/session.rs`: switched `WorkspaceManager` library store to `RwLock<Arc<LibraryStore>>` with `libraries()`, `rescan_libraries()`, and `install_uploaded_h5p()`.
  - `crates/h5p-core/src/server/{ajax.rs,ajax_post.rs,mod.rs}`: wired `POST ?action=library-upload` (streaming upload, installing libraries, copying uploaded media into session `content/`, returning updated `contentTypes`), multipart support in `action=filter`, and clear `OFFLINE_MODE` JSON errors for `library-install` / `get-content`.
  - `crates/h5p-core/tests/library_upload.rs`: added 5 tests (new library install + cache visibility, folder mismatch rejection, extraction limits, failed install leaves no visible folder, offline Hub actions); all 33 offline tests + `integration_v128` passed with zero warnings.
  - Merged `wp-16-library-upload` into `main` and pushed (`f48ff53`).
- **WP-20 Steps 1–4 (Completed):**
  - Verified in `h5peditor-library-selector.js` & `h5peditor-text.js` that `editor.getParams()` calls `.validate()` and renders red error markup on empty required fields; implemented side-effect-free `captureSnapshot()` in `crates/h5p-core/src/server/editor_bridge.js` reading `editor.selector.getCurrentLibrary()`, `form.params`, `form.metadata`, and live DOM input/`[contenteditable]` values directly.
  - Added `h5p-request-snapshot` / `h5p-snapshot-response` bridge messages, 500 ms × 10 baseline settling, authoritative `isDirty()` (5 s timeout -> dirty), fast `input`/`change` hint + 3 s focused bidirectional polling, and baseline reset on Save in `ui/src/main.ts`.
  - All checks passed (`ui build` 23.40 kB JS, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, 33 offline tests).
  - Merged `wp-20-dirty-tracking` into `main` and pushed (`4a4b9f6`).
- **WP-21 Steps 1–6 (Completed):**
  - `crates/h5p-core/src/session.rs`: made `close_session` `async` waiting on `save_lock`, added `session_summary`.
  - `crates/app-tauri/src/{commands.rs,main.rs,menu.rs}`: added per-window `window_sessions` map (`D15`), native `confirm_unsaved` (`Save` / `Don't Save` / `Cancel`), `close_window` & `cancel_quit`, `WindowEvent::CloseRequested` & `RunEvent::ExitRequested` guards, and custom `app_quit` menu item (`CmdOrCtrl+Q`).
  - `ui/src/main.ts`: added `guardUnsaved()`, removed all `window.confirm` calls, wired `close-requested`.
  - Added `crates/h5p-core/tests/session_lifecycle.rs` and `bootstrap_for_window_returns_same_session_on_second_call`; all 35 workspace tests passed with zero warnings.
  - Merged `wp-21-unsaved-guard` into `main` and pushed (`27f1661`).
- **WP-22 Steps 1–6 (Completed):**
  - `crates/app-tauri/capabilities/default.json`: expanded `"windows"` to `["main", "doc-*"]`.
  - `crates/app-tauri/src/windows.rs`: added pure `choose_open_target` (`Focus`/`Reuse`/`NewWindow`), `spawn_document_window`, `focused_window`, and 3 unit tests.
  - `crates/app-tauri/src/{commands.rs,main.rs}` & `ui/src/main.ts`: made `window.label() -> session_id` the single source of truth (removed `session_id`/`previous_session_id` from all commands), routed document menu actions via `emit_to` to focused window, handled New/Open/Quit in Rust, replaced single `initial_file` + `open-file-path` with `pending_open_files` multi-file queue + `document-loaded` event.
  - All 39 workspace tests passed with zero warnings; `grep -n 'sessionId\|previousSessionId' ui/src/main.ts` shows zero command arguments.
  - Merged `wp-22-multi-window` into `main` and pushed (`2ff5b9b`).
- **WP-23 Steps 1–5 (Completed):**
  - `crates/h5p-core/src/session.rs`: switched session work dirs to persistent `<workspaces_root>/<uuid>/` removed only on explicit `close_session`; added atomic `session.json` writes on open/create, dirty flip, `apply_editor_state`, and save; added `scan_and_prune_recoverable`, `recover_session`, and `discard_recoverable`.
  - `crates/h5p-core/src/server/editor_bridge.js`: non-strict `h5p-request-content` reads `form.params`/`form.metadata` without calling `.validate()` so 30 s autosave never paints validation errors.
  - `crates/app-tauri/{Cargo.toml,src/main.rs,src/commands.rs}` & `ui/src/main.ts`: added `tauri-plugin-single-instance` (Q7), startup orphan scan + native Recover/Discard dialog (`list_recoverable`, `confirm_recover`, `recover_document`, `discard_recoverable`), and 30 s dirty autosave (`AUTOSAVE_INTERVAL_MS = 30_000`).
  - Added `crates/h5p-core/tests/crash_recovery.rs` (2 tests); all 41 workspace tests passed with zero warnings.
  - Merged `wp-23-crash-recovery` into `main` and pushed (`1af5532`).
- **WP-24 (`24a`–`24e`, Completed — Phase 2 / v0.1 Scope Finished!):**
  - `crates/app-tauri/src/settings.rs`: atomic `<app data>/settings.json` with `library_set`, `editor_width`, `editor_language`, `window_bounds`, `recent_files`, and `split_ratio`; renames unreadable files to `settings.json.bad` and falls back to defaults; 3 unit tests (round-trip, broken file, recent-file dedup/cap/prune).
  - `crates/app-tauri/src/{windows.rs,menu.rs,commands.rs,main.rs}`: restores/saves window bounds across windows (`24b`), dynamic `File > Open Recent` submenu + `Clear Menu` (`24c`), `WindowEvent::DragDrop(DragDropEvent::Drop)` handler for `.h5p` files (`24d`), and `update_settings` IPC command.
  - `ui/{index.html,src/styles.css,src/main.ts}`: added language selector (`Auto/EN/DE/FR/ES`), persisted settings application, and draggable `#split-divider` (`24e`) with iframe pointer-event shield and persisted split ratio.
  - Final verification: `npm --prefix ui run build` (24.72 kB JS, 2.97 kB CSS), `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo test --workspace` (44 passed, 0 failed, 11 ignored), `integration_v128 --include-ignored` (3 passed), `media_pruning --include-ignored` (3 passed), and `cargo build --release -p h5p-studio-app` (14 MB binary) all green.
  - Merged `wp-24-settings-and-polish` into `main` and pushed (`a0c75b2`, `1df82cc`).
- **WP-24f + v128-only cleanup (Completed):**
  - `crates/h5p-core/src/{manifest.rs,libraries.rs}`: allowed `H5pAssetPaths::discover` & `LibraryStore::scan` to succeed when only `libraries-v128/` is present (preparing for v128-only `.app` bundling per Q1).
  - `crates/h5p-core/src/server/render.rs`: injected `H5P.externalDispatcher.on('xAPI', ...)` `postMessage` forwarder into player page.
  - `crates/app-tauri/src/{commands.rs,main.rs}` & `ui/{index.html,src/styles.css,src/main.ts}`: removed `Libraries` switcher and `switch_library_set`, locked app to `v128`, added collapsible `#xapi-panel` inspector in Preview/Split view with verb/result badges & expandable raw JSON.
  - Added tests in `tests/synthetic_engine.rs` (45 offline workspace tests passing, zero warnings).
  - Merged `wp-24f-xapi-and-v128-only` into `main` and pushed (`9221876`).
- **WP-40 Steps 1–5 (Completed):**
  - Added `@tauri-apps/cli` (`2.13.0`) to `ui/package.json` (`devDependencies`), generated 1024×1024 master icon + macOS `.icns`/`.ico`/retina PNGs into `crates/app-tauri/icons/`.
  - Updated `crates/app-tauri/tauri.conf.json`: fixed `beforeDevCommand`/`beforeBuildCommand` to `npm --prefix ../ui run ...` (Tauri executes from `crates/`), configured `bundle.icon`, and mapped `bundle.resources` strictly to v128 assets (`core/`, `editor/`, `libraries-v128/`, `core-1.28.toml`, excluding classic `libraries/`).
  - Built `target/release/bundle/macos/H5P Studio.app` (**41.52 MiB**) and `target/release/bundle/dmg/H5P Studio_0.1.0_aarch64.dmg` (**14.08 MiB**) via `(cd crates/app-tauri && CI=true ../../ui/node_modules/.bin/tauri build)`.
  - Verified `Contents/Resources/assets/h5p/core/js/h5p.js`, absence of `libraries/`, and clean standalone startup with `H5P_STUDIO_ASSETS_DIR` unset and repo `assets/` renamed. Documented command in `README.md`.
  - Merged `wp-40-bundling` into `main` and pushed (`7ab4720`).
- **WP-30 Steps 1–3 (Completed — Design Ready for Owner Review):**
  - Read `/Volumes/LUCARIO/Github/h5p-export-cli` (`README.md`, `src/{exporter,core,brand}.ts`, `src/templates/{scorm,simple}.ts`, `vendor/scorm-client/*`, and `@lumieducation/h5p-html-exporter` internals) strictly read-only.
  - Ran `node build/src/cli.js --input <temp copy of 4 fixtures> --output <temp> --format both --core 1.28` — all 4 fixtures exported cleanly with exit code 0.
  - Authored `/Volumes/LUCARIO/Github/h5p-studio/docs/exporter-design.md` with explicit `[read from code]`, `[observed in reference output]`, and `[assumed]` provenance markers plus proposed `WP-31`–`WP-34` breakdown.
  - Merged `wp-30-exporter-design` into `main` and pushed (`951fccd`).
- **macOS Cold-Start Finder Open Hotfix (Completed & Verified):**
  - Root cause: on macOS cold-start from Finder, AppKit delivers `application:openURLs:` (`RunEvent::Opened`) before Tauri's `.setup()` closure finishes calling `app.manage(StudioState)`, causing `handle.state::<StudioState>()` to panic across the Objective-C FFI boundary (`SIGABRT`).
  - Fix in `crates/app-tauri/src/main.rs`: hoisted `pending_open_files` `Arc<Mutex<VecDeque<PathBuf>>>` outside `.setup()`, shared it with `StudioState`, `app.run`, and `single-instance`, and replaced `.state::<StudioState>()` with non-panicking `.try_state::<StudioState>()` across all lifecycle event handlers.
  - Rebuilt `H5P Studio.app` (41.54 MiB) + `H5P Studio_0.1.0_aarch64.dmg` (14.09 MiB) and verified live via `open -a` for both 1-file and 2-file cold-start launches (0 crashes).
- **Manual QA Round 1 Fixes (Completed & Rebuilt):**
  - Owner confirmed `WP-05`, `WP-20`, `WP-21`, `WP-23`, and `WP-24` passed in `H5P Studio.app` (with `H5PEditor.ImageCoordinateSelector-1.2` upgraded to patch 11 + `worker-src` CSP added in `387f593`).
  - **Multi-window event scoping fix (`WP-22`):** Replaced global `listen(...)` in `ui/src/main.ts` with `getCurrentWindow().listen(...)` (Tauri's `match_any_or_filter` delivers `emit_to` events to every `EventTarget::Any` listener) and replaced the remaining `window.emit("close-requested")` / `win.emit("close-requested")` calls in `crates/app-tauri/src/{main.rs,commands.rs}` with `emit_to(...)`. Verified zero global `.emit(` calls remain in `crates/app-tauri/src`.
  - **External links in Preview (`WP-05`):** Intercepted external `http://`/`https://` link clicks in `crates/h5p-core/src/server/render.rs`, forwarded via `postMessage({ type: 'h5p-open-external', url })` to `ui/src/main.ts`, and added validated `open_external_url` command in `crates/app-tauri/src/commands.rs` opening macOS default browser via `/usr/bin/open` (plus unit test `external_url_validation_allows_only_http_and_https`).
  - Rebuilt `H5P Studio.app` (41.61 MiB) + `H5P Studio_0.1.0_aarch64.dmg` (14.10 MiB); all 46 offline workspace tests + clippy `-D warnings` pass.
  - Committed and pushed (`e59631f`).
- **WP-31–WP-34 (Phase 3 Native Rust Exporter — Completed!):**
  - **WP-31 (`2546c86`):** Added `crates/h5p-export` with nesting-safe CSS bundler (`css.rs` resolving `@import` + inlining relative `url(...)` to base64 `data:` URIs without dropping Core 1.28 CSS nesting), WCAG-contrast-checked brand CSS generator (`brand.rs`), script & `furtherH5PInlineResources` bundler (`bundle.rs` + clean-room `load_file_overrides.js`), and `export_html_external` (`HTML/index.html` + `HTML/index/<media>`).
  - **WP-32 (`3f2a01a`):** Vendored MIT `SCORM_API_wrapper.js` + 4 SCORM 1.2 `.xsd` schemas, authored clean-room SCORM 1.2-only `h5p-adaptor.js`, implemented schema-valid `imsmanifest.xml`/`metadata.xml` generator + atomic `export_scorm12` ZIP writer (`scorm.rs`), verified with live `xmllint` XSD validation and Node.js mock LMS runtime tests.
  - **WP-33 (`dda9c4b`):** Integrated `File > Export to SCORM 1.2…` (`Cmd+E`), `File > Export to Standalone HTML…` (`Cmd+Shift+E`), toolbar **Export…** button, modal Export dialog (`ui/`), and async `export_document_dialog` Tauri command (`crates/app-tauri`).
  - **WP-34:** Added `crates/h5p-export/src/main.rs` native batch CLI (`h5p-export`) and `crates/h5p-export/tests/real_fixtures.rs` exporting all 4 real fixtures to both HTML and XSD-validated SCORM 1.2 ZIPs in 3.76 s total (`TEST_M01_FillBlanks`, `TEST_M01_Guess_1`, `TEST_M01_Quiz`, `TEST_M01_SlideDeck`), 52 offline workspace tests passing with zero warnings; rebuilt `.app` + `.dmg`.
- **Housekeeping — evoltas / SkillPilot Branding, Settings Screen, MIT License & Library Management (Completed):**
  - Added `LICENSE` (MIT, `Copyright (c) 2026 evoltas GmbH`), updated `Cargo.toml` authors and `crates/app-tauri/tauri.conf.json` publisher/copyright/license metadata.
  - Bundled `Montserrat` (Medium/SemiBold/Bold/ExtraBold) for headings and `Source Sans Pro` (Regular/Semibold/Bold) for body/labels into `ui/public/fonts/`, restyled the UI in the evoltas / SkillPilot design language (`#0D7F86`, `#16D7E3`, `#042729`, `#E6F4F5`, `#F4F8F8`), and regenerated the macOS `.icns`/`.ico`/PNG icon set.
  - Slimmed the top bar down to the `H5P Studio` brand badge, `Editor | Preview | Split`, `Width` (`600px`, `1000px`, `1240px`, `Full`), and `Settings` (`Cmd+,` also added to the macOS `H5P Studio` menu); `New`, `Open`, `Save`, `Save As`, and `Export` stay in the native `File` menu.
  - Built the tabbed **Settings** screen (`General` + `Libraries`): default view mode, default editor width, default language, library-import behavior on open (`Ask every time` [default] / `Install / update automatically` / `Keep in document only`), plus searchable library list (`User` vs `Bundled`), **`Add / Update from .h5p…`**, and **`Delete`** for user-installed libraries.
  - Added `crates/h5p-core` library-management APIs (`inspect_session_library_updates`, `install_session_embedded_libraries`, `install_libraries_from_h5p_file`, `list_installed_libraries`, `delete_user_library`) + integration test (`tests/library_management.rs`), and wired automatic on-open detection + native install prompt in `crates/app-tauri` and `ui/src/main.ts`.
  - Verification: `npm --prefix ui run build`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (53 passed, 0 failed), and rebuilt `H5P Studio.app` (42.93 MiB) + `H5P Studio_0.1.0_aarch64.dmg` (14.90 MiB).
- **WP-42 — Cross-Platform Windows & Linux Builds, 3-OS CI & GitHub Release `v0.1.0` (Completed):**
  - Added Windows (`rundll32 url.dll,FileProtocolHandler`) and Linux (`xdg-open`) external browser link handling in `crates/app-tauri/src/commands.rs`, native non-macOS menu structure in `crates/app-tauri/src/menu.rs` (`Settings…` and `Quit` inside `File` menu), case-insensitive `.h5p` CLI arg matching in `crates/app-tauri/src/main.rs`, and cross-platform bundle metadata in `crates/app-tauri/tauri.conf.json` (`targets: "all"`, `category: "Education"`, NSIS `currentUser`, Linux AppImage config).
  - Upgraded `.github/workflows/ci.yml` to a 3-OS matrix (`macos-latest`, `ubuntu-22.04`, `windows-latest`) running UI build, Clippy `-D warnings`, and all 53 workspace tests — all 3 OSes passed green.
  - Published pinned Core 1.28 asset bundle (`assets-v128` prerelease, SHA-256 verified) and added `.github/workflows/release.yml` building and publishing macOS (`.dmg`), Windows (`.exe` NSIS + `.msi`), Linux (`.deb` + `.AppImage`), and `SHA256SUMS.txt` on `v*` tags.
  - Tagged and published **`v0.1.0`** at `https://github.com/benhoehne/h5p-studio/releases/tag/v0.1.0` with all 5 installers + `SHA256SUMS.txt`.

---

## Next Up (v0.1 Roadmap)

1. **WP-16 (Library upload & local install — D16, D17):** `library-upload` into writable user overlay, replaceable `LibraryStore`, archive extraction limits, and offline error messages for `library-install`/`get-content`.
2. **Phase 2 (`WP-20`–`WP-24`):** Dirty tracking, unsaved-changes guard, multi-window, crash recovery (single-instance per Q7), settings persistence & macOS polish.
