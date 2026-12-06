
### WP-22 Multi-window document model (D14, D18)

**Goal:** each open `.h5p` has its own window, and an action in one window never touches another document.

**Background (verified)**

- `main.rs`: `handle.emit("menu-action", …)` sends menu actions to every window.
- `capabilities/default.json` has `"windows": ["main"]`. The capability schema says the list accepts glob patterns.
- Commands take `session_id` from the UI. The UI keeps `currentDoc` and passes `previousSessionId`.
- `RunEvent::Opened` handles only `urls.first()` and emits before the UI listens.

**Steps**

1. Capability: change the list to `["main", "doc-*"]`.
2. State: the map from window label to session id (added in WP-21) becomes the only source for "which document does this window show". Commands take `window: tauri::WebviewWindow` and look the session up by `window.label()`. Remove the `session_id` and `previous_session_id` parameters from the commands and from the UI calls.
3. New windows: create them with `WebviewWindowBuilder` and the label `doc-<counter>`, with the same size settings as `main` in `tauri.conf.json`.
4. Decide the target window in one pure function, so that it can be tested: input is the list of windows (label, source path, changed or not, has a content type or not) and the path to open; output is "focus window X", "reuse window X" or "new window".
   - the file is already open (compare canonical paths): focus that window;
   - the asking window shows an untouched new document: reuse it;
   - otherwise: new window.
5. Menu actions: in `on_menu_event` find the focused window and send the event only to it (`emit_to`; check the exact signature in the `tauri 2.11.6` source). Actions that do not belong to a document (New, Open, Quit) are handled in Rust.
6. Files from Finder: keep a queue of paths in `StudioState`. `RunEvent::Opened` adds all URLs. When at least one window has finished `bootstrap_app`, open them through the function from step 4. Otherwise `bootstrap_app` takes the first queued path for its own window and opens the rest in new windows. Remove the `open-file-path` event.
7. Closing a window removes its entry from the map and closes its session (through the flow of WP-21).
8. Tests: the function from step 4 with the three cases; the queue (two paths before any window is ready lead to two documents).

**Done when** the tests pass and `grep -n 'sessionId\|previousSessionId' ui/src/main.ts` shows no command arguments any more (the editor and preview URLs still contain the session id).

**Needs a person**

1. Open two files. Change both. Cmd+S in one window saves only that one (check the file dates).
2. Open a file that is already open: its window comes to the front, no second copy.
3. With the app closed, select two `.h5p` files in Finder and open them (needs the bundled app from WP-40): two windows.
4. Cmd+1/2/3 change the view only in the front window.
