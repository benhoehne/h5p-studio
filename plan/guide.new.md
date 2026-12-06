# H5P Studio — Implementation Guide for Agents

This guide turns `plan.md` into work packages (WP). One package is meant for one agent. Read sections 1 and 2, then your own package. `plan.md` holds the reasons: defect ids `D1`–`D20` (section 3.3), risks `R1`–`R5` (section 6) and open questions `Q1`–`Q7` (section 5).

State of the repository at commit `8fa6bb8`: the Rust engine works and its tests pass. The desktop app starts but its UI logic never runs (D1). WP-01 fixes that and comes first.

## 1. Rules for every work package

### 1.1 Environment

- Repository: `/Volumes/LUCARIO/Github/h5p-studio` (macOS, Apple Silicon).
- Tools found on this machine: `rustc 1.87.0`, `cargo 1.87.0`, Node `v24.1.0`, npm `11.6.2`.
- Not installed (checked on 2026-12-06): `rustup`, `rustfmt`, `clippy`, `cargo tauri`. So `cargo fmt` and `cargo clippy` do not run here. Do not install toolchain parts yourself; WP-03 deals with it.
- Start every shell with `export PATH="$HOME/.cargo/bin:$PATH"`.
- H5P assets (core, editor, libraries) are not in the repository. Until WP-02 is merged, use `export H5P_STUDIO_ASSETS_DIR=/Volumes/LUCARIO/Github/Lumi_v128/assets/h5p`.
- Layout:
  - `crates/h5p-core`: engine, no dependency on Tauri or on macOS
  - `crates/app-tauri`: desktop shell (package name `h5p-studio-app`)
  - `ui/`: TypeScript shell page, built with Vite into `ui/dist`
  - `assets/h5p/core-1.28.toml`: list of core and editor files to load

### 1.2 Other repositories are read-only

`/Volumes/LUCARIO/Github/Lumi_v128`, `/Volumes/LUCARIO/Github/h5p-export-cli` and `/Volumes/LUCARIO/Github/tts` are sources of assets, fixtures and reference code. Read them, never change them. Never edit H5P vendor files (anything under `core/`, `editor/`, `libraries/`, `libraries-v128/`); behaviour is adapted in our own code.

### 1.3 Conventions taken from the existing code

- Rust errors go through `H5pError` and `h5p_core::Result`. Add a variant when none fits. No `unwrap()` or `expect()` outside tests.
- Logging uses `tracing`. No `println!` outside tests.
- Types that cross IPC or HTTP use `#[serde(rename_all = "camelCase")]`.
- Tauri commands return `Result<T, String>` and convert errors with `map_err(|e| e.to_string())`.
- A Tauri command without `async` runs on the main thread. A command that touches the file system must be `async` and do the work in `tauri::async_runtime::spawn_blocking`.
- The UI is plain TypeScript with no framework. Keep it that way.
- Rust dependencies are declared in `[workspace.dependencies]` in the root `Cargo.toml`. Do not add a crate or an npm package unless your work package names it. If you think you need one, stop and ask.

### 1.4 Scope and git

- One branch per package, named `wp-NN-short-name`, created from `main`. Do not push to `main` and do not force-push.
- Change only what your package needs. If you find another defect, write it in your report and leave the code alone.
- Do not commit `target/`, `ui/dist`, `ui/node_modules` or anything under `assets/h5p/` except `core-1.28.toml`.
- Each package adds or updates tests for what it changes.

### 1.5 Checks before you report

```bash
cd /Volumes/LUCARIO/Github/h5p-studio
export PATH="$HOME/.cargo/bin:$PATH"
npm --prefix ui run build            # tsc + vite; comes first, the Tauri crate reads ui/dist at compile time
cargo build --workspace
cargo test -p h5p-core
```

The build must finish without new compiler warnings. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` join this list once WP-03 has made them available.

After WP-02, also run `cargo test -p h5p-core -- --include-ignored` (tests that need the real H5P assets).

### 1.6 What you cannot check

You cannot see the app window. Anything that only shows inside WKWebView (does the editor render, does a dialog appear, does a video seek) needs a person. Do not report such a thing as working. List it under "Needs a person" with the exact steps to try.

### 1.7 Stop and ask when

- a step needs an answer to `Q1`–`Q7`,
- the code no longer matches what the package describes (another package changed it),
- a check in 1.5 fails for a reason outside your package,
- you would have to change the format of saved `.h5p` files or delete user files,
- a statement in this guide marked "unverified" turns out to be false.

### 1.8 Report format

1. What changed (files, one line each).
2. Commands you ran and their results. Paste the last lines of the output.
3. What you did not run or could not check.
4. Needs a person: steps to try in the app.
5. Other defects you noticed.
6. Lines of `plan.md` that are now out of date (for example measured numbers).

## 2. Order of work

"Needs" lists packages that must be merged first. "Person" means a human has to do or confirm part of it.

| WP | Title | Needs | Main files |
| --- | --- | --- | --- |
| 01 | Fix the UI entry point | none | `ui/src/main.ts`, `ui/package.json`, `README.md` |
| 02 | Assets, fixtures, honest tests | 01 | `scripts/`, `crates/h5p-core/tests/`, `manifest.rs` |
| 03 | CI and observability | 02 | `.github/`, `server/mod.rs`, `render.rs`, `editor_bridge.js` |
| 04 | Protocol smoke tests | 02 | `crates/h5p-core/tests/` |
| 05 | Manual WKWebView checklist (Person) | 01, 03 | none |
| 10 | Save integrity | 02 | `package.rs`, `session.rs`, `libraries.rs` |
| 11 | Unused media pruning | 10 | `package.rs` |
| 12 | Server lockdown | 04 | `server/*`, `ui/src/main.ts`, `commands.rs` |
| 13 | Non-blocking I/O | 12 | `commands.rs`, `server/*`, `libraries.rs`, `session.rs` |
| 14 | Learner state resume | 12 | `render.rs`, `ajax_post.rs` |
| 15 | Localization, manifest cleanup | 12 | `render.rs`, `manifest.rs`, `defaults.rs`, `core-1.28.toml` |
| 16 | Library upload and install | 10, 13 | `ajax_post.rs`, `package.rs`, `libraries.rs` |
| 20 | Reliable dirty tracking | 05 | `editor_bridge.js`, `ui/src/main.ts` |
| 21 | Unsaved-changes guard | 20 | `main.rs`, `commands.rs`, `session.rs`, `ui/src/main.ts` |
| 22 | Multi-window | 21 | `main.rs`, `commands.rs`, `menu.rs`, `capabilities/` |
| 23 | Crash recovery | 21 | `session.rs`, `main.rs`, `ui/src/main.ts` |
| 24 | Settings and polish | 22 | `app-tauri/src/`, `ui/` |
| 30–34 | Exporter and CLI | 10, Q3 | new files |
| 40–42 | Packaging | 02, Q1, Q4 | `tauri.conf.json`, `.github/` |

Rules for running packages at the same time:

- WP-01 runs alone. Nothing else starts before it is merged.
- Two packages that list the same file must not run at the same time. The server files (`crates/h5p-core/src/server/*`) are touched by WP-03, 12, 13, 14, 15 and 16: run these one after another in that order.
- `ui/src/main.ts` is touched by WP-12, 15, 20, 21, 22, 23 and 24: one at a time.
- Safe pairs: WP-04 with WP-10; WP-11 with WP-12; WP-14 with WP-15 only if one agent does both.
- WP-03 starts with a question to the owner (the Rust formatter and linter are not installed). WP-04 and WP-10 do not have to wait for the answer.
- WP-05 is the gate for Phase 2. If the editor or player does not render in the app, Phase 2 work has nothing to build on.

## 3. Work packages

Every package has the same parts: goal, background, steps, done when, needs a person.

### WP-01 Fix the UI entry point (D1, D19)

**Goal:** the code in `ui/src/main.ts` runs when the window opens.

**Background (verified):** `setViewMode` starts at line 124. Its body should end after line 128, but the closing lines are at the end of the file (lines 303–307). Everything in between is nested inside the `forEach` callback and never runs. `tsc` does not complain, because the file is valid TypeScript.

**Steps**

1. Cut lines 303–307 of `ui/src/main.ts` and paste them directly after line 128. Delete the blank line that is left at the end. The function must read:

   ```ts
   async function setViewMode(mode: ViewMode) {
     viewMode = mode;
     $workspace.className = `workspace mode-${mode}`;
     document.querySelectorAll<HTMLButtonElement>('.seg').forEach((btn) => {
       btn.classList.toggle('active', btn.dataset.mode === mode);
     });
     if (mode === 'preview' || mode === 'split') {
       await syncAndRefreshPreview();
     }
   }
   ```

   After the change `doNew`, `doOpenDialog`, `doOpenPath`, `doSave`, the `message` listener, `init` and the `void init()` call are at the top level of the module. Change nothing else in the file.
2. Add a check that fails the build when the application logic is missing from the bundle. Create `ui/scripts/check-bundle.mjs` (this script was written for the guide and has not been run):

   ```js
   import { readdirSync, readFileSync } from 'node:fs';

   const dir = new URL('../dist/assets/', import.meta.url);
   const js = readdirSync(dir)
     .filter((f) => f.endsWith('.js'))
     .map((f) => readFileSync(new URL(f, dir), 'utf8'))
     .join('\n');
   const missing = ['bootstrap_app', 'save_document', 'menu-action'].filter((s) => !js.includes(s));
   if (missing.length > 0) {
     console.error(`UI bundle lacks: ${missing.join(', ')}`);
     process.exit(1);
   }
   ```

   In `ui/package.json` change the build script to `"build": "tsc --noEmit && vite build && node scripts/check-bundle.mjs"`.
3. Prove the check works: run `git stash`, run the build on the old `main.ts` and confirm it fails with "UI bundle lacks"; then `git stash pop`. Report both results.
4. In `README.md`: replace `libraries-classic` with `libraries`, and replace "~15 KB" with the measured size of `ui/dist/assets/*.js` and `*.css`.
5. Build the app: `cargo build --release -p h5p-studio-app`.

**Done when**

- `npm --prefix ui run build` passes, including the bundle check.
- `grep -c bootstrap_app ui/dist/assets/*.js` prints 1 or more.
- The app builds.
- Your report states the new bundle sizes (they replace the numbers in `plan.md` section 3.2).

**Needs a person** (this is the first time the UI code runs in the real window, so expect surprises)

1. Start `./target/release/h5p-studio-app /Volumes/LUCARIO/Github/h5p-export-cli/test/fixtures-v128/TEST_M01_Guess_1.h5p`.
2. Expected: the status bar shows "Ready in … ms" and the editor pane shows the Guess the Answer form.
3. If the panes stay empty: this is risk R1 (loopback iframes blocked). Open the web inspector if available, copy the console errors into the report, and stop. Do not start other packages.
4. Press Preview, Split, Save As, and Cmd+1/2/3. Note what works and what does not.
5. Unverified: whether `window.confirm` (used before New and Open on a changed document) shows a dialog in the Tauri window on macOS.

### WP-02 Self-contained assets, fixtures and honest tests (D2, D3)

**Goal:** a fresh clone can get its H5P assets with scripts from this repository, and tests never pass because data was missing.

**Background (verified):** `crates/h5p-core/tests/integration_v128.rs` reads two absolute paths (lines 29–30) and returns early when they do not exist (lines 31–34). `manifest.rs` lines 54–56 look for `../Lumi_v128/assets/h5p`. The scripts `fetch-h5p-core.sh` and `sync-libraries-v128.sh` exist in `/Volumes/LUCARIO/Github/Lumi_v128/scripts`. Both compute their target as `<script dir>/../assets/h5p`, so they work unchanged from our `scripts/` folder.

**Steps**

1. Copy the two scripts into `scripts/` and keep them executable. `fetch-h5p-core.sh` needs network access (it downloads tags `1.28.0` and `moodle-1.28.2` from GitHub). `sync-libraries-v128.sh` reads `../tts/h5p_libraries/v128` by default.
2. The `classic` set has no known source yet (Q1). Until the owner answers, add `scripts/sync-libraries-classic.sh` that copies `<path>/libraries` into `assets/h5p/libraries`, with the path as first argument and `../Lumi_v128/assets/h5p` as default. Write in the script header that this is a stopgap.
3. Add `scripts/sync-fixtures.sh` that copies the four `.h5p` files from `../h5p-export-cli/test/fixtures` and `fixtures-v128` into `tests/fixtures/` at the repository root. Add `tests/fixtures/` to `.gitignore` (whether fixtures may be committed is Q2).
4. Run the scripts and report the resulting folder sizes and library counts. Expected from the review: 144 folders in `libraries`, 71 in `libraries-v128`.
5. In `manifest.rs` remove the three `Lumi_v128` candidates. Keep `H5P_STUDIO_ASSETS_DIR`, the explicit candidates, `cwd/assets/h5p` and the two paths next to the executable.
6. Create a small synthetic library set under `crates/h5p-core/tests/data/` (made-up libraries, a few hundred bytes each, committed to git):
   - `libraries/Test.Main-1.0` (runnable; depends on `Test.Dep 1.0`; editor dependency `Test.Editor 1.0`)
   - `libraries/Test.Dep-1.0`, `libraries/Test.Editor-1.0`
   - `libraries-v128/Test.Dep-1.1` and `libraries-v128/Test.Main-1.1` (depends on `Test.Dep 1.1`)
   - each with `library.json`, one `.js` file and, for the runnable ones, `semantics.json`
   - empty files `core/js/h5p.js` and `editor/scripts/h5peditor.js`, so that `H5pAssetPaths::discover` accepts the folder
7. Add a test helper that builds a `WorkspaceManager` on this data and writes a small `.h5p` into a temp folder with the `zip` crate (already a dependency of `h5p-core`).
8. Write tests on the synthetic data. They must run without any H5P assets:
   - scan counts per set
   - layer order: user overlay over `v128` over `classic` over embedded
   - exact version found; missing minor version falls back to the highest minor of the same major (current behaviour, see R3)
   - dependencies come before the libraries that need them
   - an archive with an entry named `../evil.txt` is rejected with `UnsafeArchivePath` (unverified: whether the `zip` writer lets a test create such an entry; if not, build the bytes by hand or commit a tiny archive)
   - create, `apply_editor_state`, `save_session`, re-open: main library, title and `content.json` are equal
9. Change the existing real-data test: find assets through `H5P_STUDIO_ASSETS_DIR` or `<repo>/assets/h5p` (use `env!("CARGO_MANIFEST_DIR")` to build the path; tests run with the crate folder as working directory), find fixtures in `<repo>/tests/fixtures`, mark it `#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]`, and replace the early return with a `panic!` that names the missing path.
10. Update the Quick Start in `README.md`.

**Done when**

- `grep -rn '/Volumes/' crates ui/src scripts` prints nothing.
- With `H5P_STUDIO_ASSETS_DIR` unset and `assets/h5p/libraries` moved away, `cargo test -p h5p-core` passes and `cargo test -p h5p-core -- --ignored` fails with a message that names the missing folder. Move the folder back afterwards.
- With assets and fixtures in place, `cargo test -p h5p-core -- --include-ignored` passes.

**Stop and ask** if a script would write outside this repository.

### WP-03 CI and observability (D3, D20)

**Goal:** every push is built and tested automatically, and errors that happen inside the H5P frames show up in the app log.

**Background (verified):** there is no `.github` folder. `rustfmt`, `clippy` and `rustup` are not installed on the development machine, so the code has never been checked by them. The server logs nothing per request. JavaScript errors in the editor and player frames are visible only in a web inspector.

**Steps**

1. Stop and ask the owner first (Q6): may `rustfmt` and `clippy` be installed on this machine, and how was Rust installed (there is no `rustup`)? Without them you cannot do steps 2 and 3 locally.
2. Formatting commit: run `cargo fmt --all` and commit the result alone, with no other change, so that the diff can be reviewed as "formatting only".
3. Run `cargo clippy --workspace --all-targets -- -D warnings`. Fix what it reports when the fix is mechanical. List the rest in your report instead of silencing it with `#[allow]`.
4. Add `.github/workflows/ci.yml`, running on an Apple Silicon macOS runner on every push and pull request:
   - `rustup toolchain install 1.87.0 --component rustfmt --component clippy` (GitHub runners have `rustup`; use no third-party action for this)
   - `npm --prefix ui ci`, then `npm --prefix ui run build`
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test -p h5p-core` (the tests that need real H5P assets stay ignored in CI, because the library sets come from a private repository)
5. Request logging: enable the `trace` feature of `tower-http` in the root `Cargo.toml` and add `TraceLayer::new_for_http()` to the router. Log at `debug` level, so that normal runs stay quiet. Responses with status 400 and above are logged at `warn` with method and path.
6. Client error reporting:
   - new route `POST /h5p/client-log/{session_id}`; body is JSON `{ "source": "player" | "editor", "message", "url", "line" }`; limit the body to 8 KB; write it with `tracing::warn!`; answer 204;
   - add a small inline script to the player page and the editor host page that listens for `error` and `unhandledrejection` and posts to that route with `fetch` (`keepalive: true`);
   - the editor form runs in an inner frame; in `editor_bridge.js`, inside the `iframeLoaded` callback (where `this` is the inner frame's window), register the same two listeners on `this`.
7. Tests: posting to the route answers 204; a body over the limit is rejected; the player page and the editor page contain the reporter script.

**Done when** CI is green on the branch and the tests in step 7 pass.

**Needs a person:** start the app from a terminal and open a fixture. Then break something on purpose (for example rename one library folder in a copy of the assets and point `H5P_STUDIO_ASSETS_DIR` at the copy). The terminal shows a warning that names the failing URL or the script error.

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

### WP-10 Save integrity (D4, D5, D6)

**Goal:** a save writes everything the content refers to, or fails with a message that names what is missing. A failed save leaves the previous file untouched.

**Background (verified)**

- `package.rs`, `add_dir_to_zip`: `WalkDir::new(src_dir).into_iter().filter_map(|e| e.ok())` drops entries that cannot be read.
- `session.rs`, `promote_tmp_files`: when the uploaded file is missing, the path is still rewritten without `#tmp`. When the path contains `..`, the entry is skipped without a message.
- `libraries.rs`, `visit_deps`: returns silently when a library is not found.
- `write_h5p_package_atomic`: writes to `.<name>.<uuid>.tmp`, calls `sync_all()`, then `rename`. The parent folder is not synced. When `rename` fails, the temp file stays.
- `apply_editor_state` is used by Save and by the preview refresh (`apply_preview_state`).

**Steps**

1. `add_dir_to_zip`: turn a walk error into `H5pError::SaveFailed` that contains the path. Keep the rule that names starting with `.` are left out, and say so in a comment.
2. `promote_tmp_files`: when a path ends in `#tmp` and the file exists neither in `tmp/` nor in `content/`, return `H5pError::SaveFailed("Uploaded file is missing: <path>")`. Do the same for a path with `..`. (A file can already be in `content/` because an earlier preview refresh copied it there while the editor still holds the `#tmp` path. That case is fine.)
3. `find_libraries_in_params`: count an object as a library reference only when it has a string `library` and a `params` key. This is how H5P stores sub-content, and it avoids treating an unrelated text field called `library` as a reference.
4. `LibraryStore::collect_dependencies`: also return the ids that could not be resolved, for example as `(Vec<InstalledLibrary>, Vec<LibraryId>)`. Callers:
   - `save_session`: when the list is not empty, fail with `H5pError::LibraryNotFound` listing all ids.
   - `render_player`, `handle_get_library`, `apply_editor_state`: keep going, and log each missing id with `tracing::warn!`.
5. `write_h5p_package_atomic`, before the `rename`: open the temp file with `ZipArchive`, check that `h5p.json` and `content/content.json` are present and that the number of entries equals the number written. On mismatch remove the temp file and fail.
6. After a successful `rename`, sync the parent folder (`File::open(parent)?.sync_all()`), inside `#[cfg(unix)]`. When `rename` fails, remove the temp file and return the error.
7. Tests on the synthetic data from WP-02:
   - content refers to `images/x.png#tmp` and no such file exists: the save fails, the message contains the path, and the target file has the same bytes as before;
   - content refers to `Test.Missing 1.0` (with a `params` key): the save fails and the message contains `Test.Missing-1.0`;
   - an object with `library` but without `params` does not fail the save;
   - the target path is an existing folder: the save fails, and no file ending in `.tmp` is left in the parent folder;
   - Unix only: a file in `content/` with permission `000` fails the save (skip the test when running as root).

**Done when** the tests above pass and `cargo test -p h5p-core -- --include-ignored` still passes for all fixtures.

**Trade-off to state in your report:** a package that refers to a library the app does not have can no longer be saved. Before this change it was saved without that library. If the smoke tests (WP-04) show that one of the real fixtures now fails to save, stop and report which library is missing instead of loosening the rule.

### WP-11 Unused media pruning on save

**Goal:** media files that the content no longer uses are left out of the saved `.h5p`.

**Background:** when an author replaces or deletes an image, the old file stays in the session's `content/` folder and is written into every later save. The rule below is deliberately cautious: leaving a used file out breaks the content, keeping an unused file only costs space.

**Steps**

1. In `package.rs` add a function that decides which files under `content/` to keep:
   - collect every string value in `content.json`, at any depth;
   - keep `content.json` itself;
   - keep every file that sits directly in `content/`;
   - keep a file in a subfolder when its path relative to `content/` (with `/` as separator) is contained in at least one collected string;
   - everything else is left out.
2. Pass the result to the code that writes `content/` into the archive. Do not delete anything from the work folder: the author may undo the edit, and the editor would then refer to the file again.
3. Log one `tracing::info!` line per save with the number of files left out and their paths.
4. Tests on synthetic data:
   - a package with one referenced image saves with that image;
   - after the reference is removed from the params, the saved archive does not contain the image and the work folder still does;
   - a file whose path appears inside a longer string (for example inside HTML text) is kept.
5. Test on real fixtures (`#[ignore]`): opening and saving each fixture unchanged leaves out zero files. If a file is left out, list it in your report and stop. It means some content type refers to files in a way this rule does not see.

**Done when** the tests pass and the report states, per fixture, the number of files in `content/` before and after the save.

**Not part of this package:** removing unused libraries from the archive, or cleaning the `tmp/` folder.

### WP-12 Server lockdown (D9)

**Goal:** another program or web page on the same computer cannot read or change open documents through the loopback server.

**Background (verified):** `server/mod.rs` builds a `CorsLayer` that allows any origin, method and header. No route checks a secret or the `Host` header. Scripts, stylesheets and media that H5P loads cannot send a custom header, and a cookie for an iframe from another origin may be blocked by WebKit, so the secret travels in the URL path (R2).

**Steps**

1. At server start create a secret: `uuid::Uuid::new_v4().simple().to_string()` (32 hex characters, taken from the operating system's random source). No new crate.
2. Mount the whole router under `/<secret>`. `ServerHandle::base_url` becomes `http://127.0.0.1:<port>/<secret>`. The UI already puts `serverUrl` in front of every URL it builds, so it needs no change for this step.
3. Add the prefix to `AppState` together with a small helper, and use it for every URL the server writes into a page or a JSON answer. Find them with `grep -n '"/h5p/\|/view/' crates/h5p-core/src/server/*.rs`. At the time of the review these are:
   - `render.rs`: `url`, `urlLibraries`, `libraryUrl`, `ajaxPath`, `ajax.contentUserData`, `ajax.setFinished`, the core and content style and script lists, `contentUrl`, everything under `editor`, and the `<link>` and `<script>` tags;
   - `ajax.rs`: `icon`, `css`, `javascript`, `upgradesScript`.
   URLs inside H5P's own CSS and JS files are relative to those files and keep working.
4. Remove the `CorsLayer`. The iframes are served by this server, so their requests are same-origin. The only cross-origin call is the `fetch(... { method: 'DELETE' })` for "Reset Learner State" in `ui/src/main.ts`: replace it with a new Tauri command `reset_learner_state(session_id)` that clears `user_data` of the session. Then drop the `cors` feature of `tower-http` in the root `Cargo.toml`.
5. Add a middleware (`axum::middleware::from_fn`) that answers 404 unless the `Host` header is `127.0.0.1:<port>`.
6. Move `/health` under the prefix or remove it.
7. Tighten the message channel between shell and editor frame:
   - `ui/src/main.ts`: ignore `message` events whose `ev.source` is not `$frameEditor.contentWindow`;
   - `editor_bridge.js`: ignore `message` events whose `ev.source` is not `window.parent`.
8. Tests:
   - a request without the prefix gets 404; with a wrong prefix 404; with the prefix 200;
   - a request with `Host: evil.example` gets 404;
   - every URL in the player and editor pages starts with the prefix (extend the helper from WP-04);
   - no response carries an `access-control-allow-origin` header.

**Done when** the tests pass and `cargo test -p h5p-core -- --include-ignored` passes for all fixtures.

**Needs a person:** editor and preview still load; an uploaded image still shows; CKEditor toolbars still appear (CKEditor builds its own asset URLs from `H5PEditor.basePath`); "Reset Learner State" still works.

**Stop and ask** if some H5P file turns out to request a URL that starts with `/h5p/` without the prefix. Report the file and line.

### WP-13 Non-blocking I/O (D10)

**Goal:** opening a large package or uploading a large video does not freeze the window, and serving a file does not copy the library index.

**Background (verified)**

- `commands.rs`: `bootstrap_app`, `new_document`, `open_document` and `apply_preview_state` are declared without `async`, so they run on the main thread. They extract archives, create folders or write files.
- `open_document_dialog` is `async`, but calls `open_h5p` directly on the async runtime.
- `ajax_post.rs`, `handle_file_upload`: `field.bytes().await` reads the whole upload into memory (the body limit is 512 MB), then `std::fs::write`.
- `libraries.rs`, `merged_view`: builds a new `HashMap` and clones every `InstalledLibrary` on each call. It is called for every request, including each static library file.

**Steps**

1. Make the four commands `async` and run the engine call inside `tauri::async_runtime::spawn_blocking`. Do the same for the `open_h5p` call in `open_document_dialog`. `set_dirty` and `switch_library_set` only change memory and can stay as they are.
2. Upload: write the field to the target file chunk by chunk (`field.chunk().await` with `tokio::fs::File`). Afterwards read the image size from the file (the `imagesize` crate can read from a path) instead of from memory.
3. Other handlers that read files (`read_semantics`, `read_language_raw`, `list_languages`): run them in `tokio::task::spawn_blocking`.
4. Library views without cloning:
   - `LibraryStore` keeps one prepared view per library set as `Arc<HashMap<LibraryId, InstalledLibrary>>`;
   - a session without embedded libraries uses that view directly;
   - a session with embedded libraries builds its own view once (embedded libraries first, then the prepared view on top, so that installed libraries win) and keeps it; `set_library_set` rebuilds it;
   - `merged_view` returns the `Arc`.
5. Never hold a `parking_lot` lock across an `.await`. The code follows this rule today; keep it.
6. Tests:
   - twenty requests for library files at the same time all return 200;
   - an upload of a generated 50 MB file succeeds and the stored file has the same length;
   - the precedence tests from WP-02 still pass.

**Done when**

- `grep -n 'field.bytes' crates/h5p-core/src` prints nothing.
- `grep -n '^pub fn' crates/app-tauri/src/commands.rs` lists only commands that do no file work.
- All tests pass.

**Needs a person:** open the largest available `.h5p`; the window stays responsive while it opens.

### WP-14 Learner state resume (D11)

**Goal:** an answer given in the preview is still there after "Refresh Preview", and "Reset Learner State" clears it.

**Background (verified in `core/js/h5p.js`)**

- Line 2395: `contentUserDataAjax` returns "Not signed in." when `H5PIntegration.user` is undefined. Our page data has no `user`, so the player never calls the user-data routes.
- Lines 2458–2470: when `H5PIntegration.contents['cid-<id>'].contentUserData[subContentId][dataId]` is defined, H5P uses it and does not ask the server. `render_player` always sends `[{ "state": "{}" }]`.
- Saving sends a form with `data`, `preload` and `invalidate`. `data` is `0` when the state is deleted.
- Reading expects `{ "success": true, "data": … }` and treats `data === false` as "nothing stored". `get_user_data` currently answers with the string `"false"`.

**Steps**

1. `render_player`: add `"user": { "name": "H5P Studio", "mail": "studio@localhost" }` to the page data. Unverified: what else H5P does with `user` (it is used as the actor of xAPI statements, which stay inside the app).
2. `set_user_data`: when `data` is `0`, remove the entry. Otherwise store the value together with the `preload` flag.
3. `get_user_data`: answer with the boolean `false` when nothing is stored.
4. `render_player`: build `contentUserData` from the stored entries of the session. It is an array indexed by sub-content id; entry 0 is an object from data type to stored string. When nothing is stored, keep `[{ "state": "{}" }]`.
5. In `apply_editor_state`, clear `user_data` when the new params differ from the old ones. Old state for changed content makes H5P show a "content has changed" notice or restore answers that no longer fit.
6. State stays in memory for the session. It is never written into the `.h5p`.
7. Tests (router level, as in WP-04):
   - post a state, then get the player page: the page data contains the state;
   - post `data=0`: the next player page has the empty state again;
   - reading with nothing stored answers `"data": false`;
   - changing the params clears the state.

**Done when** the tests pass.

**Needs a person:** in the preview of the Guess the Answer or Blanks fixture, give an answer, wait about ten seconds (`saveFreq` is 10), press "Refresh Preview": the answer is still there. Press "Reset Learner State": it is gone.

### WP-15 Localization and manifest cleanup (D12, D13)

**Goal:** the editor interface can be shown in German (and in any other language the editor ships), and the asset manifest is the only place that lists core and editor files.

**Background (verified)**

- `assets/h5p/editor/language/` has 30 files, among them `de.js`, `en.js`, `pt-br.js`.
- `core-1.28.toml` lists `language/en.js` in `editor_scripts`. `render.rs` adds `/h5p/editor/language/en.js` to the host page by hand.
- `editor_host_scripts` in the manifest is never read. `render.rs` hard-codes `scripts/h5peditor-editor.js`. The manifest also lists `scripts/h5peditor-init.js`, which the app does not load, because `editor_bridge.js` does that job.
- The player and editor strings in `defaults.rs` (`default_client_l10n`, copyright and metadata semantics) are English only. German versions of these strings are not part of the H5P core repository (Q5).

**Steps**

1. Language choice in `render_editor`: take `lang` from the query. Try `language/<lang>.js` in lower case, then the part before `-`, then `en`. Use the file that exists.
2. Remove `language/en.js` from `editor_scripts` in the TOML. Insert the chosen language file in code at the same position it has today (directly after `scripts/h5peditor.js`), and use the same file for the host page.
3. Set `H5PIntegration.editor.language` to the language that was actually chosen.
4. Host scripts: read `editor_host_scripts` from the manifest in `render_editor`. Remove `scripts/h5peditor-init.js` from the TOML and add a comment that `editor_bridge.js` replaces it.
5. `ui/src/main.ts`: add `&lang=<code>` to the editor URL, with `navigator.language` as the value. A setting for it comes with WP-24.
6. Core strings: change the three functions in `defaults.rs` to take a language code. They look for `assets/h5p/l10n/<lang>.json` (keys: `client`, `copyrightSemantics`, `metadataSemantics`) and fall back to the built-in English values. Add the loader and its tests. Do not write the German file: its source is the owner's decision (Q5).
7. Update `manifest_loads_core_128` and add tests: `lang=de` puts `language/de.js` into the page and into `editor.assets.js`; `lang=xx` falls back to `en.js`; `lang=pt-BR` picks `pt-br.js`.

**Done when** the tests pass, and `grep -n 'language/en.js\|h5peditor-editor.js' crates/h5p-core/src` prints nothing.

**Needs a person:** with the system language set to German, the editor buttons and field hints are German. Content-type labels come from each library's own `language/de.json` and may be missing for some libraries.

### WP-16 Library upload and local install (D16, D17)

**Goal:** an author can add a content type the app does not ship, by uploading an `.h5p` file in the editor's "Upload" tab.

**Background**

- Verified in `h5p-hub-client.js`: the upload posts a form with the fields `h5p` (the file) and `contentId` to `action=library-upload` and reads `data` from the answer.
- From memory of the H5P PHP code, not checked: the answer is `{ "success": true, "data": { "h5p": <h5p.json>, "content": <content.json>, "contentTypes": <content type cache> } }`, and the uploaded content replaces what is in the editor. Check this against `h5peditor-ajax.class.php` in `h5p/h5p-editor-php-library` (tag `moodle-1.28.2`) before you write code.
- `extract_h5p_package` has no limits on entry count or size. `WorkspaceManager.libraries` is an `Arc<LibraryStore>` that cannot change after start.

**Steps**

1. Write a one-page note first and send it to the coordinator: the exact request and answer, where the uploaded media files go so that the editor can show them, and what happens to the content that is open. Wait for a go-ahead.
2. Add limits to extraction, as constants in one place: entries, bytes per file, bytes in total. Proposed values: 20,000 entries, 1 GB per file, 2 GB in total. Exceeding a limit is `H5pError::InvalidPackage` with the limit in the message. These limits apply to opening documents too.
3. Install: for each library folder in the upload, check that `library.json` parses and that the folder name equals `<machineName>-<major>.<minor>`. Skip a library when the same version with the same or a higher patch version is already available. Otherwise copy it to `<user libraries>/.<name>.<uuid>.tmp` and rename it to `<user libraries>/<name>`.
4. Make the library index replaceable (`RwLock<Arc<LibraryStore>>` with `parking_lot`, which is already a dependency) and rescan the user folder after an install.
5. Answer `library-install` and `get-content` with a clear JSON error ("not available offline") instead of the generic "Unsupported POST action".
6. Tests: an upload with one new library installs it and the content-type cache lists it; an upload over a limit is rejected and leaves nothing in the user folder; a folder whose name does not match its `library.json` is rejected; an interrupted install (simulate by failing before the rename) leaves no visible library folder.

**Not part of this package:** libraries with an `addTo` entry. Neither library set has one. If the uploaded library has one, log a warning and write in your report what it asked for.

**Needs a person:** upload an `.h5p` of a content type that is not bundled; it appears in the content-type list and can be edited and saved.

### WP-20 Reliable dirty tracking (D7)

**Goal:** the app knows when a document has unsaved changes. Rule: showing "changed" for an unchanged document costs one extra question; showing "unchanged" for a changed document loses work. When in doubt, the document counts as changed.

**Background (verified):** `editor_bridge.js` sends `h5p-editor-dirty` on DOM `input` and `change` events in the editor form. H5P Editor has no change event of its own. Deleting a list item, reordering, drag and drop and some widgets may fire neither event. The bridge already has a way to read the current content without validation (`editor.getLibrary()` and `editor.getParams()`, used for the preview).

**Steps**

1. Read `editor/scripts/h5peditor-editor.js` in the assets folder and find out what `getParams()` does. Unverified: whether calling it has visible effects (for example validation marks on fields). If it has, stop and report.
2. Add a message pair to the bridge: the shell sends `h5p-request-snapshot`, the bridge answers with `h5p-snapshot-response` carrying one string: `JSON.stringify({ library, params, metadata })`.
3. In the shell keep a baseline string per document:
   - after a document is loaded: ask for snapshots every 500 ms until two in a row are equal (at most 10 tries), and use that as baseline. Editor widgets may add default values while they load; the baseline must be taken after that. If the snapshots never settle, mark the document as changed and log it.
   - after a successful save: take a new baseline.
4. Authoritative check, `isDirty()`: ask for a snapshot and compare it with the baseline. If the bridge does not answer within 5 seconds, return "changed".
5. Keep the existing `input`/`change` signal for the fast `●` in the title. Add a slow check: every 3 seconds, while the window has focus, run `isDirty()` and update the title and the Rust flag (`set_dirty`) in both directions. A document that returns to its saved content becomes "unchanged" again.
6. Measure how long one snapshot takes on the largest fixture (`performance.now()` around the call in the bridge) and report it. If it takes more than 50 ms, make the slow check rarer and say so.
7. Use `isDirty()` in `doNew` and `doOpenDialog` in place of `currentDoc?.dirty`.

**Done when** the build passes and your report contains the measured snapshot time and the answer to step 1.

**Needs a person** (nothing here can be tested without the window)

1. Open a fixture. The title has no `●`.
2. For each action, check that `●` appears within about 3 seconds: type in a text field; change text in a rich-text field; add a list item; delete a list item; move a list item; change the title in the metadata dialog; upload an image.
3. Undo a change by hand (type a letter, delete it): `●` goes away.
4. Save: `●` goes away.

### WP-21 Unsaved-changes guard and session lifecycle (D8, D15)

**Goal:** closing a window, quitting the app, New and Open never discard unsaved changes without asking, and never remove a work folder while a save is running.

**Background (verified)**

- `close_session` removes the session at once. `new_document` and `open_document*` close the previous session without a check. The only question to the user is `window.confirm` in the UI.
- Nothing handles the window close button or Cmd+Q.
- `bootstrap_app` creates a new session on every call.
- Available in the locked crate versions: `MessageDialogButtons::YesNoCancelCustom(String, String, String)` and `blocking_show_with_result()` in `tauri-plugin-dialog 2.7.3`; `prevent_close()` and `prevent_exit()` in `tauri 2.11.6`.

**Steps**

1. Rust, `close_session`: make it `async`. Take the session's save lock before the session is removed, so that a running save finishes first.
2. Rust, new command `confirm_unsaved(title)`: shows a native dialog "Do you want to save the changes to <title>?" with the buttons Save, Don't Save, Cancel, and returns `"save" | "discard" | "cancel"`. Run the blocking dialog call inside `spawn_blocking`.
3. UI, one function `guardUnsaved(): Promise<boolean>` that returns true when it is safe to drop the current document:
   - `isDirty()` (WP-20) is false: return true;
   - otherwise call `confirm_unsaved`; on "save" run the save and return true only if it finished (a cancelled Save As dialog or a failed save returns false); on "discard" return true; on "cancel" return false.
4. Use `guardUnsaved()` in `doNew`, `doOpenDialog` and `doOpenPath`. Remove both `window.confirm` calls.
5. Window close: in Rust handle `WindowEvent::CloseRequested`, always call `api.prevent_close()`, and emit `close-requested` to that window. The UI runs `guardUnsaved()` and, when it returns true, calls a new command `close_window` that closes the session and destroys the window. If the UI has never called `bootstrap_app` for this window (the page failed to load), close without asking.
6. Quit: handle `RunEvent::ExitRequested` the same way for every open window; exit when all windows are gone. Unverified: whether Cmd+Q through `PredefinedMenuItem::quit` reaches `ExitRequested` on macOS. If it does not, replace the predefined item with our own menu item `app_quit` with the shortcut `CmdOrCtrl+Q` and start the same flow from the menu handler.
7. `bootstrap_app`: keep a map from window label to session id in `StudioState`. A second call from the same window returns the existing session.
8. Tests in Rust:
   - hold the save lock of a session, call `close_session`, and check that it completes only after the lock is released (use `tokio::time::timeout`);
   - the function behind `bootstrap_app` returns the same session id on the second call for the same label.

**Done when** the tests pass, and `grep -n 'window.confirm' ui/src` prints nothing.

**Needs a person**

1. Change a document, press the red close button: the dialog appears. Cancel keeps the window. Don't Save closes it. Save writes the file and then closes.
2. Same with Cmd+Q, Cmd+N and Cmd+O.
3. New document without a file: Save in the dialog opens Save As; cancelling Save As keeps the window open.
4. Close an unchanged document: no dialog.

### WP-22 Multi-window document model (D14, D18)

**Goal:** each open `.h5p` has its own window, and an action in one window never touches another document.

**Background (verified)**

- `main.rs`: `handle.emit("menu-action", …)` sends menu actions to every window.
- `capabilities/default.json` has `"windows": ["main"]`. The capability schema says the list accepts glob patterns.
- Commands take `session_id` from the UI. The UI keeps `currentDoc` and passes `previousSessionId`.
- `RunEvent::Opened` handles only `urls.first()` and emits before the UI listens.

**Steps**

1. Capability: change the list to `["main", "doc-*"]`.
2. State: the map from window label to session id (added in WP-21) becomes the only source for "which document does this window show". Commands take `window: tauri::WebviewWindow` and look the session up by `window.label()`. Remove the `session_id` and `previous_session_id` parameters from the commands and from the UI calls.
3. New windows: create them with `WebviewWindowBuilder` and the label `doc-<counter>`, with the same size settings as `main` in `tauri.conf.json`.
4. Decide the target window in one pure function, so that it can be tested: input is the list of windows (label, source path, changed or not, has a content type or not) and the path to open; output is "focus window X", "reuse window X" or "new window".
   - the file is already open (compare canonical paths): focus that window;
   - the asking window shows an untouched new document: reuse it;
   - otherwise: new window.
5. Menu actions: in `on_menu_event` find the focused window and send the event only to it (`emit_to`; check the exact signature in the `tauri 2.11.6` source). Actions that do not belong to a document (New, Open, Quit) are handled in Rust.
6. Files from Finder: keep a queue of paths in `StudioState`. `RunEvent::Opened` adds all URLs. When at least one window has finished `bootstrap_app`, open them through the function from step 4. Otherwise `bootstrap_app` takes the first queued path for its own window and opens the rest in new windows. Remove the `open-file-path` event.
7. Closing a window removes its entry from the map and closes its session (through the flow of WP-21).
8. Tests: the function from step 4 with the three cases; the queue (two paths before any window is ready lead to two documents).

**Done when** the tests pass and `grep -n 'sessionId\|previousSessionId' ui/src/main.ts` shows no command arguments any more (the editor and preview URLs still contain the session id).

**Needs a person**

1. Open two files. Change both. Cmd+S in one window saves only that one (check the file dates).
2. Open a file that is already open: its window comes to the front, no second copy.
3. With the app closed, select two `.h5p` files in Finder and open them (needs the bundled app from WP-40): two windows.
4. Cmd+1/2/3 change the view only in the front window.

### WP-23 Crash recovery

**Goal:** after a crash or a power cut the app offers to restore documents that had unsaved changes.

**Background (verified):** work folders are created with `tempfile` in the system temp folder and vanish when the session is dropped. Changes live in the editor's memory until Save or a preview refresh sends them to Rust (`apply_editor_state` writes `content.json` and `h5p.json` into the work folder). Without a regular copy of the editor content there is nothing on disk to recover.

**Steps**

1. Stop and ask before you start (Q7): how should the app tell a crashed session from one that belongs to a second running copy of the app? Options: allow only one running copy (needs the crate `tauri-plugin-single-instance`), or write the process id into each work folder and check whether that process is alive. Do not pick one yourself.
2. `WorkspaceManager::new` takes a root folder for work folders. The app passes `<app data>/workspaces`; tests pass a temp folder. Each session uses `<root>/<session uuid>/`. The folder is removed only by an explicit close, never by dropping the value.
3. Write `<work folder>/session.json` with: id, source path, library set, changed flag, title, main library, time of last write. Write it to a temp name and rename it. Update it when a document is opened, when the changed flag flips, after `apply_editor_state`, and after a save.
4. Autosave in the UI: every 30 seconds, when `isDirty()` is true, read the editor content without validation and send it through `apply_preview_state`. Do not refresh the preview frame for this. The interval is a proposal; put it in one constant.
5. At start, list the folders under the root that belong to no running session:
   - `session.json` says changed: keep for recovery;
   - anything else: remove.
6. New commands: `list_recoverable()` returns title, source path and time for each; `recover(id)` opens a session from that folder, marked as changed, with the old source path; `discard_recoverable(id)` removes the folder.
7. UI: when the list is not empty at start, ask per document: Recover or Discard. A plain native dialog per document is enough.
8. Tests in Rust: create a session, apply a state, drop the manager without closing; a new manager on the same root lists one recoverable document, and recovering it gives back the same `content.json`. A session that was closed leaves no folder. A folder without `session.json` is removed at start.

**Done when** the tests pass.

**Needs a person:** change a document, wait 40 seconds, kill the app (`kill -9`), start it again: the app offers the document, and after Recover the change is there and the title shows `●`. A recovered document saves to its original path with Cmd+S.

### WP-24 Settings and polish

Small packages. All touch `ui/src/main.ts`, so run them one at a time.

- **24a Settings file.** `<app data>/settings.json` with library set, editor width, editor language. Write to a temp name and rename. An unreadable file is renamed to `settings.json.bad` and defaults are used. Tests: round trip, broken file.
- **24b Window size and position.** Store them per window on close, restore for the next window. Needs a person to confirm.
- **24c Recent files.** Up to 10 paths in the settings file, shown in a File > Open Recent submenu; paths that no longer exist are dropped when the menu is built.
- **24d Drag and drop.** Dropping an `.h5p` on a window opens it through the function from WP-22 step 4. Unverified: the name of the drop event in `tauri 2.11.6`; look it up in the crate source.
- **24e Split view divider.** A draggable divider between editor and preview, in CSS and plain TypeScript.
- **24f xAPI inspector (optional, ask before starting).** The player page forwards `H5P.externalDispatcher` xAPI events to the shell with `postMessage`; a panel lists them.

### WP-30 Exporter design (no code)

**Goal:** a design the owner can accept or change before any exporter code is written.

**Background (verified):** `/Volumes/LUCARIO/Github/h5p-export-cli` is a Node tool that exports `.h5p` to SCORM 1.2 and stand-alone HTML. It has a `--core 1.28` mode and tests. It is built on `@lumieducation/h5p-html-exporter`, `@lumieducation/h5p-server` and `simple-scorm-packager`, with vendored files under `vendor/h5p` and `vendor/scorm-client`. Its output layout per package is `<name>/SCORM/<name>.zip`, `<name>/HTML/index.html` and `<name>/HTML/index/…`.

**Steps**

1. Read `README.md` (all of it), `src/exporter.ts`, `src/core.ts`, `src/brand.ts`, `src/templates/` and `vendor/` in that repository.
2. Produce reference output: run the existing build (`node build/src/cli.js --input <copy of the four fixtures> --output <temp folder> --format both --core 1.28`). Write nothing into that repository; do not run `npm ci` or `npm run build` there. Unverified: whether its `build/` folder is up to date. If the command fails, report the error and continue with reading only.
3. Write `docs/exporter-design.md` in this repository with:
   - the exact files in each output and what each contains;
   - how core, library scripts and styles get into the HTML, and how the 1.28 styles (CSS nesting) are kept intact;
   - where the SCORM wrapper and the xAPI-to-SCORM code come from, their licences, and whether they can be reused as files;
   - the options to carry over (mastery score, max width, margins, extra CSS, language, brand colour and font) and which can wait;
   - how the Rust output will be compared with the reference: file lists and the structure of `imsmanifest.xml`, not byte equality;
   - a list of what you could not find out.
4. Propose the split into WP-31 to WP-34 with steps and "done when" for each, in the format of this guide.

**Done when** the document exists and every statement in it is marked as read from code, observed in the reference output, or assumed.

**Blocked on:** Q3 (is SCORM 2004 needed).

### WP-40 Bundling

**Goal:** a self-contained `H5P Studio.app` and `.dmg`.

**Background (verified):** `cargo tauri` is not installed and `@tauri-apps/cli` is not a dependency. `tauri.conf.json` has `bundle.targets` `app` and `dmg`, one icon (`icons/icon.png`), a file association for `h5p`, and no `resources`. `main.rs` looks for assets in `<resource dir>/assets/h5p`. `bundle.resources` accepts a list or a map from source to target path (`tauri-utils 2.9.3`).

**Steps**

1. Add `@tauri-apps/cli` (version 2) to `devDependencies` in `ui/package.json`.
2. Find out from which folder the CLI finds `crates/app-tauri/tauri.conf.json` and with which working folder it runs `beforeBuildCommand` (now `npm --prefix ../../ui run build`). Unverified; adjust the command if needed and write the working build command into `README.md`.
3. Add `"resources": { "../../assets/h5p/": "assets/h5p/" }` to `bundle`. Unverified: the exact rules for folders in this map; check the result in step 5.
4. Icons: generate the macOS icon set from `icons/icon.png` with the CLI's `icon` command and list the files in `bundle.icon`. Unverified: whether the current PNG is large enough.
5. Build. Then check and report: the `.app` contains `Contents/Resources/assets/h5p/core/js/h5p.js`; the size of the `.app` and of the `.dmg`; the app starts with `H5P_STUDIO_ASSETS_DIR` unset and the repository's `assets/` folder renamed.
6. Blocked on Q1 for anything that leaves this machine: the bundled libraries must be allowed to be redistributed.

**Needs a person:** double-click an `.h5p` file in Finder: the app opens it. Drag the `.app` to another Mac user account: it starts.

### WP-41 Signing and WP-42 other platforms

Not specified yet. WP-41 depends on Q4. WP-42 starts with a build-only CI job per platform and a list of what fails; `crates/h5p-core` has one Unix-only piece after WP-10 (the folder sync after rename).

## 4. After a package is merged

The coordinator, not the implementing agent:

1. ticks the item in `plan.md` section 4;
2. removes the fixed defects from section 3.3, or changes their text if only part was fixed;
3. replaces numbers in section 3 that the report measured anew;
4. adds defects the report found, with the next free `D` number;
5. checks the "Needs a person" list with the owner before packages that depend on it start.
