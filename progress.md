# H5P Studio — Implementation Progress

- **Active Phase:** Phase 0.1 — Make Phase 0 true
- **Active Work Package:** `WP-02` — Self-contained assets, fixtures and honest tests (`D2`, `D3`)
- **Branch:** `wp-02-assets-fixtures-tests` (from `main` after merging `WP-01`)
- **Current Point in Implementation:** `WP-01` verified working in the release app and completed. Transitioning to `WP-02`: committing/merging `WP-01` locally, creating branch `wp-02-assets-fixtures-tests`, and starting Steps 1–3 (asset and fixture sync scripts).

---

## Roadmap Overview (`plan/plan.md` & `plan/guide.new.md`)

- [ ] **Phase 0.1 — Make Phase 0 true**
  - [x] **WP-01** Fix the UI entry point (`D1`, `D19`) — *completed & manually verified*
  - [ ] **WP-02** Self-contained assets, fixtures and honest tests (`D2`, `D3`) ← **IN PROGRESS**
  - [ ] **WP-03** CI and observability (`D3`, `D20`) *(blocked on Q6 for formatter/linter)*
- [ ] **Phase 0.5 — Real-content verification**
  - [ ] **WP-04** Automated protocol smoke tests
  - [ ] **WP-05** Manual WKWebView checklist *(person)*
- [ ] **Phase 1 — Core Engine Hardening (`crates/h5p-core`)**
  - [ ] **WP-10** Save integrity (`D4`, `D5`, `D6`)
  - [ ] **WP-11** Unused media pruning on save
  - [ ] **WP-12** Server lockdown (`D9`)
  - [ ] **WP-13** Non-blocking I/O (`D10`)
  - [ ] **WP-14** Learner state resume (`D11`)
  - [ ] **WP-15** Localization and manifest cleanup (`D12`, `D13`)
  - [ ] **WP-16** Library upload and local install (`D16`, `D17`)
- [ ] **Phase 2 — Native macOS Desktop UX & Multi-Window**
  - [ ] **WP-20** Reliable dirty tracking (`D7`)
  - [ ] **WP-21** Unsaved-changes guard and session lifecycle (`D8`, `D15`)
  - [ ] **WP-22** Multi-window document model (`D14`, `D18`)
  - [ ] **WP-23** Crash recovery *(blocked on Q7)*
  - [ ] **WP-24** Settings persistence and macOS polish
- [ ] **Phase 3 — Core 1.28-Safe Exporter & CLI**
  - [ ] **WP-30** Exporter design
  - [ ] **WP-31–WP-34** HTML/SCORM export, CLI, export dialog
- [ ] **Phase 4 — Standalone Packaging & Cross-Platform Expansion**
  - [ ] **WP-40–WP-42** Bundling, signing/notarization, cross-platform CI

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

- [ ] **Step 1:** Copy `fetch-h5p-core.sh` and `sync-libraries-v128.sh` from `Lumi_v128/scripts/` into `scripts/` (executable).
- [ ] **Step 2:** Add stopgap `scripts/sync-libraries-classic.sh` (copies `<path>/libraries` into `assets/h5p/libraries`, default `../Lumi_v128/assets/h5p`).
- [ ] **Step 3:** Add `scripts/sync-fixtures.sh` (copies the 4 `.h5p` fixtures into `tests/fixtures/`) and add `tests/fixtures/` to `.gitignore`.
- [ ] **Step 4:** Run all four scripts and record resulting folder sizes and library counts.
- [ ] **Step 5:** Remove `../Lumi_v128/assets/h5p` candidates from `crates/h5p-core/src/manifest.rs`.
- [ ] **Step 6:** Create committed synthetic library set under `crates/h5p-core/tests/data/`.
- [ ] **Step 7:** Add synthetic test helper (`WorkspaceManager` + temp `.h5p` builder using `zip`).
- [ ] **Step 8:** Add offline synthetic engine tests (scan counts, layer precedence, version resolution/fallback, dependency ordering, zip-slip `UnsafeArchivePath`, create/apply/save/re-open round-trip).
- [ ] **Step 9:** Update `crates/h5p-core/tests/integration_v128.rs` to locate assets/fixtures via `H5P_STUDIO_ASSETS_DIR` or `env!("CARGO_MANIFEST_DIR")`, mark `#[ignore = "..."]`, and `panic!` on missing paths.
- [ ] **Step 10:** Update Quick Start in `README.md`.
- [ ] **Step 11:** Run all WP-02 "Done when" and section 1.5 verification checks.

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

---

## Next Up (Needs a Person before WP-02)

1. Launch `./target/release/h5p-studio-app /Volumes/LUCARIO/Github/h5p-export-cli/test/fixtures-v128/TEST_M01_Guess_1.h5p`
2. Verify status bar shows `Ready in … ms` and the editor pane renders the Guess the Answer form (validates risk `R1`).
3. If panes remain empty, inspect WebKit console errors and stop before starting further work packages.
4. Test Preview, Split, Save As, `Cmd+1`/`2`/`3`, and whether `window.confirm` displays on macOS when dirty before New/Open.
5. Once confirmed, merge `wp-01-fix-ui-entry-point` and move to **WP-02 (Self-contained assets, fixtures and honest tests)**.
