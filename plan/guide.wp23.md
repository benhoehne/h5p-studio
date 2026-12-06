
### WP-23 Crash recovery

**Goal:** after a crash or a power cut the app offers to restore documents that had unsaved changes.

**Background (verified):** work folders are created with `tempfile` in the system temp folder and vanish when the session is dropped. Changes live in the editor's memory until Save or a preview refresh sends them to Rust (`apply_editor_state` writes `content.json` and `h5p.json` into the work folder). Without a regular copy of the editor content there is nothing on disk to recover.

**Steps**

1. Stop and ask before you start (Q7): how should the app tell a crashed session from one that belongs to a second running copy of the app? Options: allow only one running copy (needs the crate `tauri-plugin-single-instance`), or write the process id into each work folder and check whether that process is alive. Do not pick one yourself.
2. `WorkspaceManager::new` takes a root folder for work folders. The app passes `<app data>/workspaces`; tests pass a temp folder. Each session uses `<root>/<session uuid>/`. The folder is removed only by an explicit close, never by dropping the value.
3. Write `<work folder>/session.json` with: id, source path, library set, changed flag, title, main library, time of last write. Write it to a temp name and rename it. Update it when a document is opened, when the changed flag flips, after `apply_editor_state`, and after a save.
4. Autosave in the UI: every 30 seconds, when `isDirty()` is true, read the editor content without validation and send it through `apply_preview_state`. Do not refresh the preview frame for this. The interval is a proposal; put it in one constant.
5. At start, list the folders under the root that belong to no running session:
   - `session.json` says changed: keep for recovery;
   - anything else: remove.
6. New commands: `list_recoverable()` returns title, source path and time for each; `recover(id)` opens a session from that folder, marked as changed, with the old source path; `discard_recoverable(id)` removes the folder.
7. UI: when the list is not empty at start, ask per document: Recover or Discard. A plain native dialog per document is enough.
8. Tests in Rust: create a session, apply a state, drop the manager without closing; a new manager on the same root lists one recoverable document, and recovering it gives back the same `content.json`. A session that was closed leaves no folder. A folder without `session.json` is removed at start.

**Done when** the tests pass.

**Needs a person:** change a document, wait 40 seconds, kill the app (`kill -9`), start it again: the app offers the document, and after Recover the change is there and the title shows `●`. A recovered document saves to its original path with Cmd+S.

### WP-24 Settings and polish

Small packages. All touch `ui/src/main.ts`, so run them one at a time.

- **24a Settings file.** `<app data>/settings.json` with library set, editor width, editor language. Write to a temp name and rename. An unreadable file is renamed to `settings.json.bad` and defaults are used. Tests: round trip, broken file.
- **24b Window size and position.** Store them per window on close, restore for the next window. Needs a person to confirm.
- **24c Recent files.** Up to 10 paths in the settings file, shown in a File > Open Recent submenu; paths that no longer exist are dropped when the menu is built.
- **24d Drag and drop.** Dropping an `.h5p` on a window opens it through the function from WP-22 step 4. Unverified: the name of the drop event in `tauri 2.11.6`; look it up in the crate source.
- **24e Split view divider.** A draggable divider between editor and preview, in CSS and plain TypeScript.
- **24f xAPI inspector (optional, ask before starting).** The player page forwards `H5P.externalDispatcher` xAPI events to the shell with `postMessage`; a panel lists them.
