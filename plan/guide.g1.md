# H5P Studio — Implementation Guide for Agents

This guide turns `plan.md` into work packages (WP). One package is meant for one agent. Read sections 1 and 2, then your own package. `plan.md` holds the reasons: defect ids `D1`–`D20` (section 3.3), risks `R1`–`R5` (section 6) and open questions `Q1`–`Q7` (section 5).

State of the repository at commit `8fa6bb8`: the Rust engine works and its tests pass. The desktop app starts but its UI logic never runs (D1). WP-01 fixes that and comes first.

## 1. Rules for every work package

### 1.1 Environment

- Repository: `/Volumes/LUCARIO/Github/h5p-studio` (macOS, Apple Silicon).
- Tools found on this machine: `rustc 1.87.0`, `cargo 1.87.0`, Node `v24.1.0`, npm `11.6.2`.
- Not installed (checked on 2026-12-06): `rustup`, `rustfmt`, `clippy`, `cargo tauri`. So `cargo fmt` and `cargo clippy` do not run here. Do not install toolchain parts yourself; WP-03 deals with it.
- Start every shell with `export PATH="$HOME/.cargo/bin:$PATH"`.
- H5P assets (core, editor, libraries) are not in the repository. Until WP-02 is merged, use `export H5P_STUDIO_ASSETS_DIR=/Volumes/LUCARIO/Github/Lumi_v128/assets/h5p`.
- Layout:
  - `crates/h5p-core`: engine, no dependency on Tauri or on macOS
  - `crates/app-tauri`: desktop shell (package name `h5p-studio-app`)
  - `ui/`: TypeScript shell page, built with Vite into `ui/dist`
  - `assets/h5p/core-1.28.toml`: list of core and editor files to load

### 1.2 Other repositories are read-only

`/Volumes/LUCARIO/Github/Lumi_v128`, `/Volumes/LUCARIO/Github/h5p-export-cli` and `/Volumes/LUCARIO/Github/tts` are sources of assets, fixtures and reference code. Read them, never change them. Never edit H5P vendor files (anything under `core/`, `editor/`, `libraries/`, `libraries-v128/`); behaviour is adapted in our own code.

### 1.3 Conventions taken from the existing code

- Rust errors go through `H5pError` and `h5p_core::Result`. Add a variant when none fits. No `unwrap()` or `expect()` outside tests.
- Logging uses `tracing`. No `println!` outside tests.
- Types that cross IPC or HTTP use `#[serde(rename_all = "camelCase")]`.
- Tauri commands return `Result<T, String>` and convert errors with `map_err(|e| e.to_string())`.
- A Tauri command without `async` runs on the main thread. A command that touches the file system must be `async` and do the work in `tauri::async_runtime::spawn_blocking`.
- The UI is plain TypeScript with no framework. Keep it that way.
- Rust dependencies are declared in `[workspace.dependencies]` in the root `Cargo.toml`. Do not add a crate or an npm package unless your work package names it. If you think you need one, stop and ask.

### 1.4 Scope and git

- One branch per package, named `wp-NN-short-name`, created from `main`. Do not push to `main` and do not force-push.
- Change only what your package needs. If you find another defect, write it in your report and leave the code alone.
- Do not commit `target/`, `ui/dist`, `ui/node_modules` or anything under `assets/h5p/` except `core-1.28.toml`.
- Each package adds or updates tests for what it changes.

### 1.5 Checks before you report

```bash
cd /Volumes/LUCARIO/Github/h5p-studio
export PATH="$HOME/.cargo/bin:$PATH"
npm --prefix ui run build            # tsc + vite; comes first, the Tauri crate reads ui/dist at compile time
cargo build --workspace
cargo test -p h5p-core
```

The build must finish without new compiler warnings. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` join this list once WP-03 has made them available.

After WP-02, also run `cargo test -p h5p-core -- --include-ignored` (tests that need the real H5P assets).

### 1.6 What you cannot check

You cannot see the app window. Anything that only shows inside WKWebView (does the editor render, does a dialog appear, does a video seek) needs a person. Do not report such a thing as working. List it under "Needs a person" with the exact steps to try.

### 1.7 Stop and ask when

- a step needs an answer to `Q1`–`Q7`,
- the code no longer matches what the package describes (another package changed it),
- a check in 1.5 fails for a reason outside your package,
- you would have to change the format of saved `.h5p` files or delete user files,
- a statement in this guide marked "unverified" turns out to be false.

### 1.8 Report format

1. What changed (files, one line each).
2. Commands you ran and their results. Paste the last lines of the output.
3. What you did not run or could not check.
4. Needs a person: steps to try in the app.
5. Other defects you noticed.
6. Lines of `plan.md` that are now out of date (for example measured numbers).
