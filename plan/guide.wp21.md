
### WP-21 Unsaved-changes guard and session lifecycle (D8, D15)

**Goal:** closing a window, quitting the app, New and Open never discard unsaved changes without asking, and never remove a work folder while a save is running.

**Background (verified)**

- `close_session` removes the session at once. `new_document` and `open_document*` close the previous session without a check. The only question to the user is `window.confirm` in the UI.
- Nothing handles the window close button or Cmd+Q.
- `bootstrap_app` creates a new session on every call.
- Available in the locked crate versions: `MessageDialogButtons::YesNoCancelCustom(String, String, String)` and `blocking_show_with_result()` in `tauri-plugin-dialog 2.7.3`; `prevent_close()` and `prevent_exit()` in `tauri 2.11.6`.

**Steps**

1. Rust, `close_session`: make it `async`. Take the session's save lock before the session is removed, so that a running save finishes first.
2. Rust, new command `confirm_unsaved(title)`: shows a native dialog "Do you want to save the changes to <title>?" with the buttons Save, Don't Save, Cancel, and returns `"save" | "discard" | "cancel"`. Run the blocking dialog call inside `spawn_blocking`.
3. UI, one function `guardUnsaved(): Promise<boolean>` that returns true when it is safe to drop the current document:
   - `isDirty()` (WP-20) is false: return true;
   - otherwise call `confirm_unsaved`; on "save" run the save and return true only if it finished (a cancelled Save As dialog or a failed save returns false); on "discard" return true; on "cancel" return false.
4. Use `guardUnsaved()` in `doNew`, `doOpenDialog` and `doOpenPath`. Remove both `window.confirm` calls.
5. Window close: in Rust handle `WindowEvent::CloseRequested`, always call `api.prevent_close()`, and emit `close-requested` to that window. The UI runs `guardUnsaved()` and, when it returns true, calls a new command `close_window` that closes the session and destroys the window. If the UI has never called `bootstrap_app` for this window (the page failed to load), close without asking.
6. Quit: handle `RunEvent::ExitRequested` the same way for every open window; exit when all windows are gone. Unverified: whether Cmd+Q through `PredefinedMenuItem::quit` reaches `ExitRequested` on macOS. If it does not, replace the predefined item with our own menu item `app_quit` with the shortcut `CmdOrCtrl+Q` and start the same flow from the menu handler.
7. `bootstrap_app`: keep a map from window label to session id in `StudioState`. A second call from the same window returns the existing session.
8. Tests in Rust:
   - hold the save lock of a session, call `close_session`, and check that it completes only after the lock is released (use `tokio::time::timeout`);
   - the function behind `bootstrap_app` returns the same session id on the second call for the same label.

**Done when** the tests pass, and `grep -n 'window.confirm' ui/src` prints nothing.

**Needs a person**

1. Change a document, press the red close button: the dialog appears. Cancel keeps the window. Don't Save closes it. Save writes the file and then closes.
2. Same with Cmd+Q, Cmd+N and Cmd+O.
3. New document without a file: Save in the dialog opens Save As; cancelling Save As keeps the window open.
4. Close an unchanged document: no dialog.
