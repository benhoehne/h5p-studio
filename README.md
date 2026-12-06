# H5P Studio

A fast, reliable native desktop editor and player for **H5P Core 1.28** `.h5p` packages, built with a pure Rust core (`h5p-core`) and a lightweight Tauri v2 shell (targeting macOS Apple Silicon first, expandable to Windows and Linux).

## Architecture

- **`crates/h5p-core`**: OS-agnostic Rust engine with:
  - Declarative H5P Core 1.28 / Editor 1.28 asset manifest (`assets/h5p/core-1.28.toml`)
  - Zero-copy layered library store (`libraries` + `libraries-v128` + user overlay) with full multi-version support (`machineName-major.minor`)
  - Safe streaming `.h5p` ZIP extraction (zip-slip protected) and atomic `tmp -> fsync -> rename` package saving
  - Explicit `DocumentSession` state machine with serialized per-document save locks and dirty tracking
  - Embedded `axum` loopback HTTP server (`127.0.0.1:0`) with HTTP byte-range support for `<video>`/`<audio>`, H5P Core 1.28 player/editor rendering, and local H5P AJAX endpoints (100% offline-capable)
- **`crates/app-tauri`**: Tauri v2 native desktop shell using macOS `WKWebView`, native menus, native Open/Save dialogs, and typed IPC.
- **`ui/`**: Thin, owned TypeScript shell (~27 kB JS + ~4.3 kB CSS, no React/MUI bloat) with Edit / Preview / Split View modes (draggable divider), configurable editor width & language (`EN`/`DE`/`FR`/`ES`), and a live xAPI Event Inspector.

## Quick Start (macOS Apple Silicon)

Ensure Rust (`~/.cargo/bin`) and Node.js are available. Populate the gitignored H5P Core 1.28 assets and libraries inside `./assets/h5p` (or point `H5P_STUDIO_ASSETS_DIR` at an existing asset root):

```bash
# 1. Fetch H5P Core 1.28.0 + Editor 1.28.2 from GitHub and sync v128 libraries/fixtures
./scripts/fetch-h5p-core.sh
./scripts/sync-libraries-v128.sh
./scripts/sync-fixtures.sh

# 2. Run offline workspace tests (synthetic library set, no external assets needed)
cargo test --workspace

# 3. Run real-asset / real-fixture tests
cargo test -p h5p-core -- --include-ignored

# 4. Build UI + run the native macOS ARM app in dev
npm --prefix ui ci && npm --prefix ui run build
cargo run -p h5p-studio-app

# 5. Build self-contained H5P Studio.app + .dmg (bundles Core 1.28 + libraries-v128 only)
(cd crates/app-tauri && CI=true ../../ui/node_modules/.bin/tauri build)
# Outputs:
#   target/release/bundle/macos/H5P Studio.app
#   target/release/bundle/dmg/H5P Studio_0.1.0_aarch64.dmg
```
