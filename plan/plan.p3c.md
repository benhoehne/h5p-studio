- **D11 (medium, Verified) Learner state is neither stored nor restored.** The page data has no `H5PIntegration.user`, and H5P core skips every user-data request in that case (`h5p.js` line 2395, "Not signed in."). `render_player` also always sends `contentUserData: [{ "state": "{}" }]`. The `content-user-data` routes exist, but the player never calls them. → WP-14
- **D12 (medium, Verified) Editor language is fixed to English.** `language/en.js` is hard-coded in the manifest and in `render_editor`; `?lang=` only sets `H5PIntegration.editor.language`. The editor ships 30 language files. → WP-15
- **D13 (low, Verified) Manifest is not the single source.** `editor_host_scripts` is defined but unused (the host scripts are hard-coded in `render.rs`); `load_from_file` is unused; `embedded_v128()` is hard-wired in `main.rs`. → WP-15
- **D14 (medium, Inferred) Finder "open" on cold start is probably lost.** `RunEvent::Opened` emits `open-file-path` immediately; the listener is registered later in `init()`. Only the first URL is handled. → WP-22
- **D15 (low, Verified) `bootstrap_app` creates a new session on every call** (for example after a webview reload) and never closes the old one. → WP-21
- **D16 (low, Verified) Hub UI is enabled but its actions fail.** `hubIsEnabled: true`, while `library-upload`, `library-install` and `get-content` return HTTP 400. → WP-16
- **D17 (low, Verified) No limits on archive extraction** (entry count, uncompressed size). → WP-16
- **D18 (medium, Verified) Two things block multi-window.** Menu events are emitted to all windows (`handle.emit("menu-action", …)`), so every window would react to Save. The capability file grants IPC permissions to the window label `main` only. → WP-22
- **D19 (low, Verified) Documentation drift.** `README.md` names a `libraries-classic` layer (the directory is `libraries`) and gives a different UI size than the plan. → WP-01
- **D20 (low, Verified) No formatter or linter has run on the code.** `rustfmt`, `clippy` and `rustup` are not installed on the development machine (`cargo fmt` and `cargo clippy` answer "no such command"). → WP-03

### 3.4 How to run and test locally

```bash
cd /Volumes/LUCARIO/Github/h5p-studio
export PATH="$HOME/.cargo/bin:$PATH"

# Core tests (need H5P assets; today they are found in ../Lumi_v128/assets/h5p)
cargo test --release -p h5p-core -- --nocapture

# Build UI and app, then launch with a real Core 1.28 .h5p file
npm --prefix ui ci && npm --prefix ui run build
cargo build --release -p h5p-studio-app
./target/release/h5p-studio-app \
  /Volumes/LUCARIO/Github/h5p-export-cli/test/fixtures-v128/TEST_M01_Guess_1.h5p
```

Until WP-01 is merged the window shows the toolbar and two empty panes.
