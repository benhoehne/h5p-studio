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
