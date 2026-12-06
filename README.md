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
- **`ui/`**: Thin, owned TypeScript shell (21.39 kB JS + 2.61 kB CSS, no React/MUI bloat) with Edit / Preview / Split View modes, configurable editor width, and instant `v128` / `classic` library set switching.

## Quick Start (macOS Apple Silicon)

Ensure Rust (`~/.cargo/bin`) and Node.js are available. By default during local development, H5P Studio auto-discovers `assets/h5p` from `H5P_STUDIO_ASSETS_DIR`, `./assets/h5p`, or `../Lumi_v128/assets/h5p`.

```bash
# Run h5p-core tests (including Core 1.28 library & package tests)
cargo test -p h5p-core

# Build UI + run the native macOS ARM app
cd ui && npm install && npm run build && cd ..
cargo run -p h5p-studio-app
```
