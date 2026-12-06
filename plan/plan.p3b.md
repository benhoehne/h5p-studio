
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
