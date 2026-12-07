# H5P Studio

A fast, offline-first native desktop editor, live player, and **SCORM 1.2 / Standalone HTML** exporter for **H5P Core 1.28** `.h5p` packages — built in Rust + Tauri v2 by **[evoltas GmbH](https://evoltas.de)** (MIT License).

## Features

- **Native H5P Core 1.28 Editor & Live Preview**
  - **Editor**, **Preview**, and **Split View** (with draggable divider)
  - Responsive **Preview Width** switcher (`600px`, `1000px`, `1240px`, `Full`) while keeping the editor comfortably capped at `1000px`
  - Built-in collapsible **xAPI Event Inspector** in Preview/Split view
  - Multi-window editing with native macOS/Windows/Linux menus, recent files, drag-and-drop, crash recovery, and unsaved-changes protection
  - 100% offline capable — bundles H5P Core 1.28, H5P Editor 1.28, and Core 1.28 libraries
- **Native SCORM 1.2 & Standalone HTML Export (`crates/h5p-export`)**
  - Export directly from **File → Export to SCORM 1.2…** (`Cmd/Ctrl+E`) or **File → Export to Standalone HTML…** (`Cmd/Ctrl+Shift+E`)
  - Pure-Rust nesting-safe CSS bundler (preserves Core 1.28 CSS nesting), WCAG-checked brand color overrides, schema-valid SCORM 1.2 `imsmanifest.xml` / `metadata.xml`, and clean-room `h5p-adaptor.js`
  - Also ships as a fast standalone batch CLI (`h5p-export`)
- **Settings & Local Library Management (`Cmd/Ctrl+,`)**
  - Configure default view mode, default preview width, editor/player language (`Auto`, `EN`, `DE`, `FR`, `ES`), and library-import behavior
  - **Content Type Hub (Official H5P Hub & [Catharsis](https://github.com/otacke/catharsis)):** Bundles all 53 officially published H5P Hub content types for Core 1.28, and lets you configure either the official H5P Hub (`https://api.h5p.org/v1`), a custom **[Catharsis](https://github.com/otacke/catharsis)** Hub server URL, or pure **Offline** mode in **Settings → Libraries**
  - Automatically detects new or higher-patch libraries inside opened `.h5p` files (asks by default, configurable to automatic or document-only)
  - Inspect, add/update from `.h5p`, and delete user-installed libraries in **Settings → Libraries**

## Download

Prebuilt self-contained installers are published on the [GitHub Releases](../../releases) page:

| Platform | Installer |
| --- | --- |
| **macOS (Apple Silicon)** | `H5P.Studio_<version>_aarch64.dmg` |
| **Windows (x64)** | `H5P.Studio_<version>_x64-setup.exe` (NSIS per-user) or `H5P.Studio_<version>_x64_en-US.msi` |
| **Linux (x64)** | `H5P.Studio_<version>_amd64.AppImage` or `H5P.Studio_<version>_amd64.deb` |

> **macOS note:** Current macOS builds are ad-hoc signed (not yet Apple-notarized). On first launch, right-click **H5P Studio.app → Open**, or run:
> ```bash
> xattr -dr com.apple.quarantine "/Applications/H5P Studio.app"
> ```

## Architecture

- **`crates/h5p-core`** — OS-agnostic Rust engine:
  - Declarative H5P Core 1.28 / Editor 1.28 asset manifest (`assets/h5p/core-1.28.toml`)
  - Layered library store (`libraries-v128` + writable user overlay) with multi-version resolution (`machineName-major.minor`)
  - Zip-slip-protected streaming `.h5p` extraction and atomic `tmp → fsync → rename` saving with unused-media pruning
  - Session lifecycle, per-document save locks, crash-recovery workspaces, and embedded `axum` loopback server (`127.0.0.1:0`) with per-launch secret prefix and HTTP byte-range support
- **`crates/h5p-export`** — Native Rust exporter library & CLI (`h5p-export`) for Standalone HTML and SCORM 1.2 `.zip` packages.
- **`crates/app-tauri`** — Tauri v2 desktop shell for macOS, Windows, and Linux with native menus, dialogs, single-instance handling, and file associations.
- **`ui/`** — Lightweight TypeScript + Vite frontend (~34 kB JS + ~11 kB CSS) styled in the evoltas / SkillPilot design language (`Montserrat` + `Source Sans Pro`).

## Building from Source

### Prerequisites

- Rust `1.87+` (`rustup`)
- Node.js `22+`
- On Linux (Debian/Ubuntu):
  ```bash
  sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libxdo-dev libssl-dev libxml2-utils
  ```

### Populate H5P Core 1.28 Assets

The bundled H5P Core 1.28 runtime, editor, and libraries are gitignored (`assets/h5p/{core,editor,libraries-v128}`).

**Option A — One-command download (recommended):**

```bash
# Downloads and SHA-256 verifies the pinned Core 1.28 runtime, editor, and libraries bundle
./scripts/fetch-assets-v128.sh
```

**Option B — Assemble directly from upstream H5P:**

```bash
# Fetch official H5P Core 1.28.0 + Editor 1.28.2 from GitHub
./scripts/fetch-h5p-core.sh

# Download all officially published H5P Hub content types compatible with Core 1.28
./scripts/fetch-official-libraries.sh

# Or sync a custom local directory of Core 1.28 libraries (folders containing library.json)
./scripts/sync-libraries-v128.sh /path/to/libraries-v128

# Optional: copy local .h5p packages into tests/fixtures/ for --include-ignored tests
./scripts/sync-fixtures.sh /path/to/h5p-fixtures
```

You can also point H5P Studio at an existing asset directory without copying via `H5P_STUDIO_ASSETS_DIR=/path/to/assets/h5p`.

### Test, Run, and Bundle

```bash
# 1. Build frontend UI
npm --prefix ui ci && npm --prefix ui run build

# 2. Run offline workspace tests (synthetic library set, works without external assets)
cargo test --workspace

# 3. Run real-asset / real-fixture integration & golden export tests
cargo test -p h5p-core -- --include-ignored
cargo test -p h5p-export --test real_fixtures -- --include-ignored

# 4. Run the desktop app in dev mode
cargo run -p h5p-studio-app

# 5. Build self-contained installers for the current OS
(cd crates/app-tauri && CI=true ../../ui/node_modules/.bin/tauri build)
```

### Export CLI (`h5p-export`)

```bash
# Export an .h5p package to SCORM 1.2 (.zip)
cargo run --release -p h5p-export -- \
  --assets ./assets/h5p \
  --format scorm \
  --mastery-score 75 \
  --language de \
  --output ./out/module.zip \
  ./input/module.h5p

# Export an .h5p package to Standalone HTML (folder with index.html + index/<media>)
cargo run --release -p h5p-export -- \
  --assets ./assets/h5p \
  --format html \
  --output ./out/module-html \
  ./input/module.h5p
```

## Automated Releases (CI/CD)

- **CI (`.github/workflows/ci.yml`):** Runs UI build, `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` on macOS, Linux, and Windows.
- **Release (`.github/workflows/release.yml`):** Pushing a version tag (e.g. `git tag -a v0.1.0 -m "H5P Studio v0.1.0" && git push origin v0.1.0`) builds and publishes macOS (`.dmg`), Windows (`.exe` + `.msi`), Linux (`.deb` + `.AppImage`), and `SHA256SUMS.txt` to GitHub Releases.

## License

MIT License — Copyright (c) 2026 **evoltas GmbH**. See [`LICENSE`](./LICENSE) for details.

