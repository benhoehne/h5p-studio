
### WP-03 CI and observability (D3, D20)

**Goal:** every push is built and tested automatically, and errors that happen inside the H5P frames show up in the app log.

**Background (verified):** there is no `.github` folder. `rustfmt`, `clippy` and `rustup` are not installed on the development machine, so the code has never been checked by them. The server logs nothing per request. JavaScript errors in the editor and player frames are visible only in a web inspector.

**Steps**

1. Stop and ask the owner first (Q6): may `rustfmt` and `clippy` be installed on this machine, and how was Rust installed (there is no `rustup`)? Without them you cannot do steps 2 and 3 locally.
2. Formatting commit: run `cargo fmt --all` and commit the result alone, with no other change, so that the diff can be reviewed as "formatting only".
3. Run `cargo clippy --workspace --all-targets -- -D warnings`. Fix what it reports when the fix is mechanical. List the rest in your report instead of silencing it with `#[allow]`.
4. Add `.github/workflows/ci.yml`, running on an Apple Silicon macOS runner on every push and pull request:
   - `rustup toolchain install 1.87.0 --component rustfmt --component clippy` (GitHub runners have `rustup`; use no third-party action for this)
   - `npm --prefix ui ci`, then `npm --prefix ui run build`
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test -p h5p-core` (the tests that need real H5P assets stay ignored in CI, because the library sets come from a private repository)
5. Request logging: enable the `trace` feature of `tower-http` in the root `Cargo.toml` and add `TraceLayer::new_for_http()` to the router. Log at `debug` level, so that normal runs stay quiet. Responses with status 400 and above are logged at `warn` with method and path.
6. Client error reporting:
   - new route `POST /h5p/client-log/{session_id}`; body is JSON `{ "source": "player" | "editor", "message", "url", "line" }`; limit the body to 8 KB; write it with `tracing::warn!`; answer 204;
   - add a small inline script to the player page and the editor host page that listens for `error` and `unhandledrejection` and posts to that route with `fetch` (`keepalive: true`);
   - the editor form runs in an inner frame; in `editor_bridge.js`, inside the `iframeLoaded` callback (where `this` is the inner frame's window), register the same two listeners on `this`.
7. Tests: posting to the route answers 204; a body over the limit is rejected; the player page and the editor page contain the reporter script.

**Done when** CI is green on the branch and the tests in step 7 pass.

**Needs a person:** start the app from a terminal and open a fixture. Then break something on purpose (for example rename one library folder in a copy of the assets and point `H5P_STUDIO_ASSETS_DIR` at the copy). The terminal shows a warning that names the failing URL or the script error.
