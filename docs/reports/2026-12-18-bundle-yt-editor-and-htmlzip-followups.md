# 2026-12-18: next bundle: #11 and the HTML ZIP follow-ups

Worked locally on two branches in parallel (one agent each), merged into the local branch `integrate/next`. Nothing
pushed; it ships with the next bundled release.

## #11: YouTube Error 153 in the Interactive Video editor (macOS, Linux)

Cause: H5P's `H5PEditor.Editor` writes the editor into an `about:blank` iframe with `document.write`. WebKit
(WKWebView, WebKitGTK) then sends no Referer from that frame, and YouTube refuses embeds without one ("Error 153").
Chromium (WebView2 on Windows) sends one. H5P.Video already passes `origin`, so that parameter is not the fix.

Fix (8ad1e60, our own code, no H5P hotfix): when the frame has loaded, `editor_bridge.js` replaces the frame's history
entry with its own URL (`history.replaceState`). WebKit then sends `Referer: http://127.0.0.1:<port>/` (origin only).

Checked:

| Engine | Before | After |
|---|---|---|
| Playwright WebKit, IV editor step 2 | no Referer, Error 153 | Referer sent, video plays (7 s) |
| System WKWebView (macOS, editor page top-level) | Error 153 | video title and duration shown |
| WebKitGTK 4.1 in Docker (Ubuntu 24.04 + GStreamer codecs), IV editor step 2 | "Fehler 153" | video shown, ready to play |
| Playwright Chromium | worked | still works (7.2 s) |

Also checked with the fix: the player page in both Playwright engines, the IV editor saving (title change round trip,
YouTube path kept), frame resizing, the Drag and Drop and Course Presentation editors (load and save), and
reload/back/forward (one editor frame, Referer still sent). Not checked: inside the real app (Tauri window), WebView2. The HTML ZIP menu entry and save dialog were not
clicked either.

## HTML ZIP export follow-ups (from the PR #6 review)

b51b83f: `h5p-export --format htmlzip` (alias `html-zip`) writes `<out>/<stem>/HTML-ZIP/<stem>.zip`; `both` still means
html + scorm. File menu: "Export to Standalone HTML (.zip)…" (no shortcut). A ZIP save name like `Lesson 1.2` now
gets `.zip` appended. The ZIP export test compares the archive with a folder export of the same session. README
updated. Dropped: "remember the last export format". Every way into the dialog is a menu entry that names a format,
so a remembered format would never be used.

## Local gate on `integrate/next` (Rust 1.87.0)

| Platform | Result |
|---|---|
| macOS: fmt, clippy `-D warnings`, test | pass: 29 test groups, 106 passed |
| macOS `--ignored` | only the four known failures from CLAUDE.md |
| Linux (Docker arm64): clippy, test | pass: 29 groups, 106 passed |
| Windows 11 (`win-test`): npm build, clippy, test | pass: 29 groups, 105 passed (one `#[cfg(unix)]` test) |

## Open

- Release: waiting for the owner (bundled releases only). Answer on #11 once released.
- #7, #8, #9: waiting for Thomas.
