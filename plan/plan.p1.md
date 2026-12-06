# H5P Studio — Rewrite Plan & Architecture

> **Target repository:** `https://github.com/benhoehne/h5p-studio` (`/Volumes/LUCARIO/Github/h5p-studio`)
> **Primary target:** macOS Apple Silicon (`arm64`), designed from day one to expand cleanly to macOS Intel, Windows, and Linux.
> **Core goals:** Reliability, speed, low footprint, zero data loss, first-class **H5P Core 1.28** support, and 100% owned code.
> **Last reviewed:** 2026-12-06 against commit `8fa6bb8`.
> **Companion document:** `implementation-guide.md` (work packages `WP-xx` for implementing agents).

Labels used in this document:

- **Verified**: reproduced on 2026-12-06 by running a command or reading the code at `8fa6bb8`.
- **Inferred**: follows from reading the code, not yet observed at runtime.
- **Claimed**: stated in the original Phase 0 write-up, not reproduced in the review.
- **Open**: needs a decision or a fact nobody has yet.

---

## 1. Why a Clean Rewrite

This section is kept from the original plan. The statements about the Lumi fork and `h5p-cli` were not re-checked in the 2026-12-06 review, except the library counts and sizes, which match.

### Problems in the Electron Lumi Fork (`Lumi_v128`)
- **Black-box frontend (`client/`, 26 MB):** Pre-compiled minified bundle with no source in the repo; trivial changes required patching hashed JS bundles, and upstream UI bugs (e.g. double `PATCH` requests per save) could not be cleanly fixed.
- **Fragile IPC loop:** Menu → `BrowserWindow.getFocusedWindow()` → URL scraping for `contentId` → Socket.IO emit → HTTP `PATCH` (twice) → Socket.IO `save` → ZIP export → snackbar emit. Breaks with multiple windows and stalls on mid-chain errors.
- **Data-loss hazards:** Closing a window deletes working content immediately without checking dirty state or waiting for an in-flight save; `temporaryFileLifetime` was set to 1 minute (`1 * 60 * 1000`); Express 4 async handlers lacked `try/catch` and returned HTTP 200 on errors.
- **Heavy SaaS backend & bloat:** `@lumieducation/h5p-server` assumes a multi-tenant web LMS, lags behind Core 1.28 (requiring runtime monkey-patching of `node_modules`), fails offline against the H5P Hub, and its `h5p-html-exporter` strips CSS nesting used by Core 1.28. Copying 160+ library folders (~68 MB) on startup + Electron (~383 MB `dist/`) caused slow startup and high RAM usage.

### Why Not Build on `https://github.com/h5p/h5p-cli`
- `h5p-cli` is a great **protocol reference** (proving the local H5P backend is only ~12–15 routes, plus Split View and learner-state resume/reset), **not** a reliable runtime foundation:
  - Maps libraries only by `machineName` (`output[id] = folder`), making it **impossible to host multiple `major.minor` versions of the same library side by side** (our bundled libraries have 12 multi-version libraries such as `H5P.Question`, `H5P.InteractiveBook`, `H5P.CoursePresentation`).
  - Built around a single global mutable `session` object, synchronous `fs.*Sync` I/O in HTTP handlers, `execSync('git clone ...')`, and Node.js + Express packaging overhead.

Two of the hazards listed above currently exist in our own code as well: sessions are dropped without a dirty check (D8) and HTTP handlers do synchronous file I/O (D10). See section 3.3.
