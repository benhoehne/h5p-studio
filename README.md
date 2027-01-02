# H5P Studio

A fast, offline-first native desktop editor, live player, and **SCORM 1.2 / Standalone HTML** exporter for **H5P Core 1.28** `.h5p` packages — built in Rust + Tauri v2 by **[evoltas GmbH](https://evoltas.de)** (MIT License).

## Features

- **Native H5P Core 1.28 Editor & Live Preview**
  - **Editor**, **Preview**, and **Split View** (with draggable divider; the preview follows changes in the editor)
  - Responsive **Preview Width** switcher (`600px`, `1000px`, `1240px`, `Full`) while keeping the editor comfortably capped at `1000px`
  - Built-in collapsible **xAPI Event Inspector** in Preview/Split view
  - Multi-window editing with native macOS/Windows/Linux menus, recent files, drag-and-drop, crash recovery, and unsaved-changes protection
  - Bundles official **H5P Core 1.28** and **H5P Editor 1.28** — no third-party content type libraries are bundled in the installer; libraries are loaded on demand from the H5P Content Type Hub (`https://hub-api.h5p.org/v1`) and cached locally for full offline editing
- **Native SCORM 1.2 & Standalone HTML Export (`crates/h5p-export`)**
  - Export directly from **File → Export to SCORM 1.2…** (`Cmd/Ctrl+E`), **File → Export to Standalone HTML…** (`Cmd/Ctrl+Shift+E`) or **File → Export to Standalone HTML (.zip)…** (one `.zip` with `index.html` + `index/<media>`)
  - Pure-Rust nesting-safe CSS bundler (preserves Core 1.28 CSS nesting), WCAG-checked brand color overrides, schema-valid SCORM 1.2 `imsmanifest.xml` / `metadata.xml`, and a small SCORM 1.2 `h5p-adaptor.js`
  - Exported pages load no fonts or stylesheets from other servers: such an `@import` or `@font-face` source in a library is left out, and the text uses the next font of the list
  - Also ships as a fast standalone batch CLI (`h5p-export`)
  - A package without `content/content.json` is refused with an error, in the app and in the CLI
- **Settings & Local Library Management (`Cmd/Ctrl+,`)**
  - Configure default view mode, default preview width, editor/player language (`Auto`, `EN`, `DE`, `FR`, `ES`), and library-import behavior
  - **Content Type Hub (Official H5P Hub & [Catharsis](https://github.com/otacke/catharsis)):** Connects to the official H5P Hub (`https://hub-api.h5p.org/v1`) on first load to browse and install official content types, or switch to a custom **[Catharsis](https://github.com/otacke/catharsis)** Hub server URL or pure **Offline** mode in **Settings → Libraries**
  - Automatically detects new or higher-patch libraries inside opened `.h5p` files (asks by default, configurable to automatic or document-only)
  - Inspect, add/update from `.h5p`, and delete user-installed libraries in **Settings → Libraries**. Every installation asks first and puts either all libraries of a package in place or none

## Download

Prebuilt installers are published on the [GitHub Releases](https://github.com/benhoehne/h5p-studio/releases) page:

| Platform | Installer |
| --- | --- |
| **macOS (Apple Silicon & Intel Universal)** | `H5P.Studio_<version>_universal.dmg` |
| **Windows (x64)** | `H5P.Studio_<version>_x64-setup.exe` (NSIS per-user) or `H5P.Studio_<version>_x64_en-US.msi` |
| **Linux (x64)** | `H5P.Studio_<version>_amd64.AppImage` or `H5P.Studio_<version>_amd64.deb` |

> **Auto-Updates:** H5P Studio checks GitHub Releases (`latest.json`) automatically on startup using Ed25519 signature verification (configurable in **Settings → General**, or trigger manually via **Check for Updates…**).

> **macOS note:** Releases after v0.3.7 are signed with a Developer ID and notarized by Apple, so they open without extra steps. v0.3.7 and older are ad-hoc signed: right-click **H5P Studio.app → Open** on first launch.

## Content Type Hub & Custom Hubs (Catharsis)

Official H5P Studio releases bundle **H5P Core 1.28** and **H5P Editor 1.28** without pre-bundling third-party content type libraries:

- **Formulas:** The one exception is the add-on `H5P.MathDisplay` 1.0.50 (with MathJax 4), which typesets LaTeX such as `\(x^2\)`. No content type depends on it and the Hub does not offer it, so it ships with the app. If you install a version yourself, the newer one of the two is used.
- **First launch (Official H5P Hub):** H5P Studio connects automatically to `https://hub-api.h5p.org/v1` and loads the catalog of officially published H5P content types. **Get** and **Update** show what will be added or replaced, with source and licenses, and after your OK install the content type and its dependencies into your local library store (`<app data>/libraries`), where they remain available offline.
- **Custom Hub ([Catharsis](https://github.com/otacke/catharsis)):** Open **Settings → Libraries** (`Cmd/Ctrl+,`), switch **Content Type Hub** to **Custom Hub (Catharsis)**, enter your Catharsis server URL (e.g. `https://catharsis.example.org`), and click **Sync Hub**. H5P Studio supports Catharsis's `POST /sites`, `POST /content-types` (with site UUID), and `GET /content-types/:machineName` (including `referToOrigin` redirects).
- **Offline / Local `.h5p` packages:** Switch **Content Type Hub** to **Offline (local only)** at any time, or add/update libraries directly from `.h5p` files in **Settings → Libraries** (or automatically when opening `.h5p` files containing new/updated libraries).

## Architecture

- **`crates/h5p-core`** — OS-agnostic Rust engine:
  - Declarative H5P Core 1.28 / Editor 1.28 asset manifest (`assets/h5p/core-1.28.toml`)
  - Layered library store (`bundled-libraries` shipped with the app + optional local `libraries` and `libraries-v128` + writable `<app data>/libraries` user overlay + the libraries inside the opened package, used for that document when missing or a newer patch) with multi-version resolution (`machineName-major.minor`)
  - Built-in H5P Content Type Hub & Catharsis HTTP client (`hub.rs`, pure-Rust `rustls`)
  - Zip-slip-protected streaming `.h5p` extraction and atomic `tmp → fsync → rename` saving with unused-media pruning
  - Session lifecycle, per-document save locks, crash-recovery workspaces, and embedded `axum` loopback server (`127.0.0.1:0`) with per-launch secret prefix and HTTP byte-range support
  - Serve-time compatibility hotfixes for known bugs in third-party H5P code (`compat.rs`), applied only to the served files, never to disk or saved packages — see [`docs/compat-hotfixes.md`](./docs/compat-hotfixes.md)
- **`crates/h5p-export`** — Native Rust exporter library & CLI (`h5p-export`) for Standalone HTML (folder or `.zip`) and SCORM 1.2 `.zip` packages.
- **`crates/app-tauri`** — Tauri v2 desktop shell for macOS, Windows, and Linux with native menus, dialogs, single-instance handling, and file associations.
- **`ui/`** — Lightweight TypeScript + Vite frontend (~36 kB JS + ~12 kB CSS) styled in the evoltas / SkillPilot design language (`Montserrat` + `Source Sans Pro`).

## Building from Source

### Prerequisites

- Rust `1.87+` (`rustup`)
- Node.js `22+`
- On Linux (Debian/Ubuntu):
  ```bash
  sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libxdo-dev libssl-dev libxml2-utils
  ```

### Populate H5P Core 1.28 Assets

The bundled H5P Core 1.28 runtime and editor are gitignored (`assets/h5p/{core,editor}`). Fetch them directly from upstream H5P:

```bash
# Required: fetch official H5P Core 1.28.0 + Editor 1.28.2 from GitHub
./scripts/fetch-h5p-core.sh

# Required for building the desktop app (Tauri bundles assets/h5p/mathjax/): fetch a trimmed MathJax 2.7.9
# (SHA-1 checked) so formulas of legacy H5P.MathDisplay versions render offline instead of loading MathJax
# from cdnjs. (Minimum to just compile without it: mkdir -p assets/h5p/mathjax)
./scripts/fetch-mathjax.sh

# Required for building the desktop app (Tauri bundles assets/h5p/bundled-libraries/): build H5P.MathDisplay 1.0.50
# from its pinned source (needs npm). (Minimum to just compile without it: mkdir -p assets/h5p/bundled-libraries)
./scripts/fetch-mathdisplay.sh

# Optional: pre-download all official H5P Hub content types locally (not bundled in releases)
./scripts/fetch-official-libraries.sh

# Optional: sync a custom local directory of Core 1.28 libraries (folders containing library.json)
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
# Run from the repository root: the H5P assets are found in ./assets/h5p (or set H5P_STUDIO_ASSETS_DIR).
# --input takes one .h5p file or a folder of them; each package gets its own folder below --output.

# SCORM 1.2 -> ./out/module/SCORM/module.zip
cargo run --release -p h5p-export -- \
  --input ./input/module.h5p \
  --output ./out \
  --format scorm \
  --masteryScore 75 \
  --language de

# Standalone HTML -> ./out/module/HTML/ (index.html + index/<media>)
cargo run --release -p h5p-export -- \
  --input ./input/module.h5p \
  --output ./out \
  --format html

# Standalone HTML as one .zip (same layout) -> ./out/module/HTML-ZIP/module.zip
cargo run --release -p h5p-export -- \
  --input ./input/module.h5p \
  --output ./out \
  --format htmlzip

# All options
cargo run --release -p h5p-export -- --help
```

## Automated Releases (CI/CD)

- **CI (`.github/workflows/ci.yml`):** Runs UI build, `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` on macOS, Linux, and Windows.
- **Release:** in four steps, so that the macOS app can be signed and notarized on the maintainer's Mac:
  1. Tag locally (`git tag -a v0.3.8 -m "H5P Studio v0.3.8"`) and run `scripts/package-macos.sh --tag v0.3.8`. It builds, signs, notarizes and staples the universal macOS app, its `.dmg` and the updater archive. Problems with signing show up here, before anything is pushed.
  2. `git push origin v0.3.8` starts `.github/workflows/release.yml`. It fetches official H5P Core 1.28 & Editor 1.28, builds Windows (`.exe` + `.msi`) and Linux (`.deb` + `.AppImage`), and puts them into a **draft** release.
     Both steps run `scripts/check-package.sh` on every built package (`.app`, `.deb`, `.AppImage`, `-setup.exe`, `.msi`): the bundled H5P.MathDisplay, H5P core and editor, MathJax and the notices must be inside.
  3. Install one of the built packages with an empty profile (no app data, no H5P.MathDisplay in the library folder), make new content, type a formula such as `\(\pi r^2\)` and look at the preview: it has to be typeset.
  4. `scripts/finish-release.sh v0.3.8` checks all files and writes `latest.json` and `SHA256SUMS.txt`; with `--publish` it uploads them and makes the release public. Installed apps see the update only then.
- **Answers to issues:** a condition or known limit named in an answer ("works once … is installed") becomes a tracked task the same day.

## License

MIT License — Copyright (c) 2026 **evoltas GmbH**. See [`LICENSE`](./LICENSE) for details. Notices for third-party software in the app and in exports are in [`THIRD_PARTY_NOTICES.md`](./THIRD_PARTY_NOTICES.md).

