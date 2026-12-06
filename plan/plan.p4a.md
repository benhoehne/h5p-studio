---

## 4. Phased Implementation Roadmap

Every item has a "done when" condition that can be checked with a command or a named observation. Work package ids refer to `implementation-guide.md`, which has the steps for WP-01 to WP-24, WP-30 and WP-40. WP-31 to WP-34 get their steps from the design in WP-30; WP-41 and WP-42 are not specified yet.

### Phase 0.1 — Make Phase 0 true (next step)
- [ ] **WP-01 Fix the UI entry point (D1, D19).** Done when the built bundle contains the IPC command names. The runtime check (the app requests `/view/editor/<sid>`) needs a person until WP-03 adds request logging.
- [ ] **WP-02 Self-contained assets, fixtures and honest tests (D2, D3).** Port `scripts/fetch-h5p-core.sh` and `scripts/sync-libraries-v128.sh` from `Lumi_v128` (moved here from Phase 4, because nothing is reproducible without them). Done when no test contains an absolute path, the engine tests run on a small synthetic library set inside the repo, and tests that need the real H5P assets fail (instead of passing) when the assets are missing.
- [ ] **WP-03 CI and observability (D3, D20).** Blocked on Q6 for the formatter and linter part. Format, lint, test and UI build on every push; request logging in the server; JavaScript errors from the H5P iframes forwarded to the Rust log. Done when a JS error thrown in the player appears in the app log.

### Phase 0.5 — Real-content verification
Split into a part agents can run and a part that needs a person in front of the app.
- [ ] **WP-04 Automated protocol smoke tests.** For every fixture and both library sets: open, render player and editor pages, request every asset URL they reference, save, re-open, compare `content.json` and the media list. One test sends a `Range` header and expects `206`.
- [ ] **WP-05 Manual WKWebView checklist.** First item: the loopback iframes load at all (R1). Then:
  - compound types: Interactive Book, Course Presentation, Interactive Video, Question Set, Column, Dialog Cards, Image Hotspots, Guess the Answer
  - rich-text editing: toolbars, tables, links
  - media upload and playback: image dimensions and cropping, `.mp3`/`.m4a`, `.mp4`/`.webm` with seeking
  - opening an older minor version under `v128` (R3)
  - saved output opens in H5P Studio, in Moodle, and in `h5p-export-cli`
  - Removed from the original list: math through `H5P.MathDisplay`. Neither library set contains that library or any library with an `addTo` entry (Verified), so there is nothing to test until a user installs one.
  - Blocked on fixtures for most of the listed types (Q2).

### Phase 1 — Core Engine Hardening (`crates/h5p-core`)
- [ ] **WP-10 Save integrity (D4, D5, D6).** Done when tests show: an unreadable file, a missing upload or a missing library fails the save with a message naming it, and the previous file on disk is byte-identical afterwards.
- [ ] **WP-11 Unused media pruning on save.** Leave out files under `content/` that `content.json` no longer mentions. Conservative rule: a file is kept if its relative path occurs anywhere in a string value of `content.json`. Files are left out of the archive only, never deleted from the work directory. Done when an unedited fixture saves with zero files left out and a deleted image is left out.
- [ ] **WP-12 Server lockdown (D9).** Per-launch secret as a URL path prefix, no cross-origin access, `Host` check. Done when a request without the secret gets `404`.
- [ ] **WP-13 Non-blocking I/O (D10).** Done when no synchronous command or handler does file work, uploads are streamed to disk, and the library view is not cloned per request.
- [ ] **WP-14 Learner state resume (D11).** Done when state stored by the player is present in the next rendered player page.
- [ ] **WP-15 Localization and manifest cleanup (D12, D13).** Editor language packs for at least `en` and `de`, a mechanism for localized core strings and metadata/copyright semantics. The German core strings themselves are open (Q5); the fetched core assets contain no language files.
- [ ] **WP-16 Library upload and local install (D16, D17).** `POST /h5p/ajax/{sid}?action=library-upload`, install into the writable user overlay with an atomic directory rename, extraction limits. `addTo.editor` / `addTo.player` support waits until a library that needs it exists, since only user-installed libraries can; WP-16 records what such a library asks for.
- Tests are part of each work package, not a separate item.
