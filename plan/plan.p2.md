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
