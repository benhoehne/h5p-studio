
## 2. Order of work

"Needs" lists packages that must be merged first. "Person" means a human has to do or confirm part of it.

| WP | Title | Needs | Main files |
| --- | --- | --- | --- |
| 01 | Fix the UI entry point | none | `ui/src/main.ts`, `ui/package.json`, `README.md` |
| 02 | Assets, fixtures, honest tests | 01 | `scripts/`, `crates/h5p-core/tests/`, `manifest.rs` |
| 03 | CI and observability | 02 | `.github/`, `server/mod.rs`, `render.rs`, `editor_bridge.js` |
| 04 | Protocol smoke tests | 02 | `crates/h5p-core/tests/` |
| 05 | Manual WKWebView checklist (Person) | 01, 03 | none |
| 10 | Save integrity | 02 | `package.rs`, `session.rs`, `libraries.rs` |
| 11 | Unused media pruning | 10 | `package.rs` |
| 12 | Server lockdown | 04 | `server/*`, `ui/src/main.ts`, `commands.rs` |
| 13 | Non-blocking I/O | 12 | `commands.rs`, `server/*`, `libraries.rs`, `session.rs` |
| 14 | Learner state resume | 12 | `render.rs`, `ajax_post.rs` |
| 15 | Localization, manifest cleanup | 12 | `render.rs`, `manifest.rs`, `defaults.rs`, `core-1.28.toml` |
| 16 | Library upload and install | 10, 13 | `ajax_post.rs`, `package.rs`, `libraries.rs` |
| 20 | Reliable dirty tracking | 05 | `editor_bridge.js`, `ui/src/main.ts` |
| 21 | Unsaved-changes guard | 20 | `main.rs`, `commands.rs`, `session.rs`, `ui/src/main.ts` |
| 22 | Multi-window | 21 | `main.rs`, `commands.rs`, `menu.rs`, `capabilities/` |
| 23 | Crash recovery | 21 | `session.rs`, `main.rs`, `ui/src/main.ts` |
| 24 | Settings and polish | 22 | `app-tauri/src/`, `ui/` |
| 30–34 | Exporter and CLI | 10, Q3 | new files |
| 40–42 | Packaging | 02, Q1, Q4 | `tauri.conf.json`, `.github/` |

Rules for running packages at the same time:

- WP-01 runs alone. Nothing else starts before it is merged.
- Two packages that list the same file must not run at the same time. The server files (`crates/h5p-core/src/server/*`) are touched by WP-03, 12, 13, 14, 15 and 16: run these one after another in that order.
- `ui/src/main.ts` is touched by WP-12, 15, 20, 21, 22, 23 and 24: one at a time.
- Safe pairs: WP-04 with WP-10; WP-11 with WP-12; WP-14 with WP-15 only if one agent does both.
- WP-03 starts with a question to the owner (the Rust formatter and linter are not installed). WP-04 and WP-10 do not have to wait for the answer.
- WP-05 is the gate for Phase 2. If the editor or player does not render in the app, Phase 2 work has nothing to build on.
