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
