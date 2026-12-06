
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
