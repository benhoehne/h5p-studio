
### WP-12 Server lockdown (D9)

**Goal:** another program or web page on the same computer cannot read or change open documents through the loopback server.

**Background (verified):** `server/mod.rs` builds a `CorsLayer` that allows any origin, method and header. No route checks a secret or the `Host` header. Scripts, stylesheets and media that H5P loads cannot send a custom header, and a cookie for an iframe from another origin may be blocked by WebKit, so the secret travels in the URL path (R2).

**Steps**

1. At server start create a secret: `uuid::Uuid::new_v4().simple().to_string()` (32 hex characters, taken from the operating system's random source). No new crate.
2. Mount the whole router under `/<secret>`. `ServerHandle::base_url` becomes `http://127.0.0.1:<port>/<secret>`. The UI already puts `serverUrl` in front of every URL it builds, so it needs no change for this step.
3. Add the prefix to `AppState` together with a small helper, and use it for every URL the server writes into a page or a JSON answer. Find them with `grep -n '"/h5p/\|/view/' crates/h5p-core/src/server/*.rs`. At the time of the review these are:
   - `render.rs`: `url`, `urlLibraries`, `libraryUrl`, `ajaxPath`, `ajax.contentUserData`, `ajax.setFinished`, the core and content style and script lists, `contentUrl`, everything under `editor`, and the `<link>` and `<script>` tags;
   - `ajax.rs`: `icon`, `css`, `javascript`, `upgradesScript`.
   URLs inside H5P's own CSS and JS files are relative to those files and keep working.
4. Remove the `CorsLayer`. The iframes are served by this server, so their requests are same-origin. The only cross-origin call is the `fetch(... { method: 'DELETE' })` for "Reset Learner State" in `ui/src/main.ts`: replace it with a new Tauri command `reset_learner_state(session_id)` that clears `user_data` of the session. Then drop the `cors` feature of `tower-http` in the root `Cargo.toml`.
5. Add a middleware (`axum::middleware::from_fn`) that answers 404 unless the `Host` header is `127.0.0.1:<port>`.
6. Move `/health` under the prefix or remove it.
7. Tighten the message channel between shell and editor frame:
   - `ui/src/main.ts`: ignore `message` events whose `ev.source` is not `$frameEditor.contentWindow`;
   - `editor_bridge.js`: ignore `message` events whose `ev.source` is not `window.parent`.
8. Tests:
   - a request without the prefix gets 404; with a wrong prefix 404; with the prefix 200;
   - a request with `Host: evil.example` gets 404;
   - every URL in the player and editor pages starts with the prefix (extend the helper from WP-04);
   - no response carries an `access-control-allow-origin` header.

**Done when** the tests pass and `cargo test -p h5p-core -- --include-ignored` passes for all fixtures.

**Needs a person:** editor and preview still load; an uploaded image still shows; CKEditor toolbars still appear (CKEditor builds its own asset URLs from `H5PEditor.basePath`); "Reset Learner State" still works.

**Stop and ask** if some H5P file turns out to request a URL that starts with `/h5p/` without the prefix. Report the file and line.
