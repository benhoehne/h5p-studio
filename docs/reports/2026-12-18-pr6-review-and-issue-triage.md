# 2026-12-18: PR #6 review and issue triage

## Issues

- **#2** (editing old Drag & Drop activities): Thomas confirmed the 0.3.5 fix works. Closed as completed with a
  comment that points to #9.
- **#9** (new, `enhancement`): "LaTeX-Formeln im Drag-&-Drop-Editor darstellen". Thomas's follow-up point from #2.
  Lumi typesets formulas on the Drag & Drop editor canvas, H5P Studio shows raw LaTeX there. Cause: the editor
  never loads H5P.MathDisplay. Add-ons are attached only in `render_player`, and `handle_get_library` (ajax.rs)
  returns no add-ons. Lumi uses h5p-nodejs-library's `editorAddons` (DragQuestion, CoursePresentation,
  InteractiveVideo → H5P.MathDisplay). The issue lists what a fix has to respect: local MathJax config on the editor
  page, no typesetting inside CKEditor fields.
- **#7** (Drupal rejects saved `.h5p`: directory entries in the archive, missing `h5p.json` fields) and **#8**
  (Interactive Video preview: YouTube sound but no picture; Lumi behaves the same) are from Thomas (2026-12-17).
  Both are handled below, as is #9.

## PR #6: Standalone HTML as ZIP (outside contributor)

One commit (7745af9) on top of v0.3.5. It adds a third export format `htmlzip` (`index.html` + `index/<media>` at the
archive root) and moves the atomic ZIP writer from `scorm.rs` into a shared `archive.rs`.

### Verified locally (no GitHub Actions run)

| Platform | Steps | Result |
|---|---|---|
| macOS (Apple Silicon) | `npm ci` + build, `fmt --check`, `clippy -D warnings`, `test --workspace` (Rust 1.87.0) | pass |
| Linux (Docker arm64) | clippy + test | pass, 26 test groups ok |
| Windows 11 (`win-test`) | npm ci + build, clippy + test | pass, 26 test groups ok (`save_integrity` 6 vs 7: one `#[cfg(unix)]` test) |
| macOS, `--ignored` export tests | real fixtures | only the known `TEST_M01_SlideDeck.h5p` `../fonts/` failure (as on `main`) |

ZIP vs folder export on all four real fixtures: same file list, byte-identical media, `index.html` identical after
normalising two sources of randomness that are already on `main` (random content id, `HashSet` order of root
libraries in `bundle.rs`).

### Review findings (checked by separate agents that tried to refute them)

Nothing in the PR's own code blocks it. The SCORM refactor changes no behaviour (only the fallback temp name for
non-UTF-8 targets changes, `scorm.zip` → `export.zip`). Overwriting an existing ZIP works on Windows and macOS (run,
including with a reader holding the file open), but no test covers it.

Already on `main`, made visible by the PR:

- **Security (should-fix):** content paths were screened only for `..` and a leading `/`, which isn't enough on
  Windows. Fixed in v0.3.6, see "Content path fix" below. Details are kept out of the repository.
- **Non-reproducible exports:** random content id (`bundle.rs:333`, also the SCORM manifest identifier) and
  `HashSet` order of root libraries (`bundle.rs:158-166`). JS and CSS library blocks change order between exports.
  Dependencies always come first as long as the dependency graph has no cycles (none among the 146/144 installed
  libraries). A cycle would break that order silently (`visit_deps` gives no error).
- ZIP entries are dated 1980-01-01 (`zip` built without the `time` feature). Media is read whole into memory per file.
  A name like "Lesson 1.2" gets no `.zip` appended.

Follow-ups for the PR itself: the CLI (`--format`) and README don't mention the ZIP option, there's no menu entry,
and the dialog doesn't remember the last format. The new test checks a fixed entry list instead of comparing with
the folder export.

Recommendation: merge after the security fix (or together with it), then file the follow-ups.

## Issue fixes

- **#7 (PR #10):** two causes, both confirmed in `h5p.classes.php` of h5p-php-library and in Thomas's file:
  1. Directory entries (`zip.add_directory` in `add_dir_to_zip`). The validator checks every entry containing `/`
     against the extension whitelist, so `X/styles/` fails. Thomas's file has 15 of them, the same 15 Drupal lists.
  2. `"authors": []` and `"changes": []`. `isValidRequirement` validates `[]` as one entry, so `name/role` and
     `date/author/log` are "missing". H5P's own export leaves out empty optional fields.

  Fix: write files only, and leave out optional `h5p.json` fields that are `null`, `""`, `[]` or `{}` (new
  `H5pJson::to_package_json`). Tests in `crates/h5p-core/tests/package_compat.rs` fail on `main` and pass with the
  fix. H5P's PHP validator (h5p-php-library, `php:8.3-cli` in Docker): Thomas's original file is invalid with 21
  errors, the same file re-saved with the fix is valid. Local gate green on macOS, Linux and Windows; CI green on all
  three. Answer posted on #7; the issue stays open until Thomas confirms.
- **#8 (Interactive Video, sound but no picture on Linux Mint):** not reproducible on macOS (WebKit and Chromium, several
  window sizes). In Docker with Ubuntu 24.04 (Mint 22.2's base) and WebKitGTK 2.52.6, stock Ubuntu can't decode
  YouTube's audio, so nothing plays; with the GStreamer codec packages, Interactive Video with YouTube plays with
  picture (software rendering). Lumi fails the same way for Thomas, so the cause is most likely his graphics stack
  (GPU driver, DMA-BUF renderer or GStreamer GL sink). Answer posted with test steps for the WebKitGTK switches
  (`WEBKIT_DISABLE_DMABUF_RENDERER`, `WEBKIT_DISABLE_COMPOSITING_MODE`, `WEBKIT_GST_DISABLE_GL_SINK`) and a request for
  `inxi -G` and an MP4 test. No code change.
- **#9 (LaTeX in the Drag and Drop editor):** the editor now loads H5P.MathDisplay for Drag and Drop, Course
  Presentation and Interactive Video, as Lumi does (editor add-ons), with the bundled MathJax and a config that skips
  CKEditor fields. Five CSS rules in H5P.Components, H5P.DragQuestion and H5PEditor.DragQuestion pulled formulas
  apart; serve-time hotfixes exclude MathJax output from them (also applied in HTML and SCORM exports). MathDisplay
  1.0.40 (MathJax 4) stopped double clicks on formulas from reaching DragNBar elements; a DragNBar CSS hotfix fixes
  that. Checked in WebKit and Chromium: formulas outside their boxes 10/10 before, 0/10 after, in the editor and in
  the player (also with DragQuestion 1.15 content). Saving keeps raw LaTeX, no external requests. Course Presentation
  editor checked in WebKit; Interactive Video editor in Chromium only (in WebKit the YouTube test video hit #11). Documented in
  `docs/compat-hotfixes.md` sections 3 and 4. Answer posted after the release.
- **#11 (new):** YouTube "Error 153" in the Interactive Video editor on macOS and Linux. WebKit sends no Referer from
  H5P's `about:blank` editor frame; the player and Windows are fine. Filed as a bug, not fixed in this release.

## Content path fix (should-fix from the PR #6 review)

New `h5p_core::paths::is_plain_relative_path`: a path is accepted only if it is not empty, has no `\`, `:` or NUL,
and every `/`-separated part is a plain name (no `.`, `..`, empty part, root or prefix). It replaces the `..` checks in
the export bundler, the server's content and upload routes, library file serving and the promotion of uploaded files
on save. All 1606 preloaded paths of the installed libraries pass the rule. New tests (`tests/content_paths.rs`, an
export test in `html_export.rs`) fail without the fix and pass with it. Release notes mention it only in general terms.

## Release v0.3.6

One combined merge, as agreed: branch `integrate/0.3.6` from `main` (13f66b0) with merge commits for PR #10, the #9
branch, the content path fix and PR #6 (one test-file conflict each time, resolved by keeping all tests), then the
version bump (8859d0f, same three files as v0.3.5). PR #6's ZIP export takes its file list from
`build_export_bundle`, so the path check and the library hotfixes cover it too. Pushed to `main` as a fast-forward;
GitHub marked #10 and #6 as merged.

Local gate on the merged tree (Rust 1.87.0):

| Platform | Steps | Result |
|---|---|---|
| macOS | npm ci + build, fmt, clippy `-D warnings`, test | pass: 29 test groups, 104 passed |
| macOS, `--ignored` | real assets and fixtures | 8 passed, 4 failed: exactly the four known failures from CLAUDE.md |
| Linux (Docker arm64) | clippy, test | pass: 29 groups, 104 passed |
| Windows 11 (`win-test`) | npm ci + build, clippy, test | pass: 29 groups, 103 passed (one `#[cfg(unix)]` test) |
| Windows, path proof | throwaway harness with the path cases from the review; HTML ZIP, SCORM and folder export | pass: nothing outside the content folder in any export (the same harness failed before the fix). Some cases are covered by the unit tests only |

CI on `main` (8859d0f): green on Linux, Windows and macOS. Tag `v0.3.6` (annotated, like v0.3.5) → `release.yml`
green on all three builds; release published (not a draft) with installers, `.sig` files, `SHA256SUMS.txt` and
`latest.json` (version 0.3.6, four platforms, signatures present). "What's new in v0.3.6" added to the release notes
with `gh release edit`. The path fix appears there only as "stricter file path checks". Not run: a smoke test of
the published installers (all checks used debug builds and test harnesses).

Posted after the release: answer on #9, a short note on #7 (fix released, re-save once), a thank-you on PR #6
(mentions the CLI/README follow-up). #7, #8 and #9 stay open until Thomas confirms.

Cleanup: path-check test folders on the laptop (`D:\eubuild\run|src|target\pathcheck`) and the throwaway harness in
`D:\eubuild\src\h5p-studio` deleted. Local worktrees and the six merged branches removed (symlinks unlinked first),
scratch build folders deleted. Remote branch `fix/issue-7-drupal-package` (PR #10's head) deleted.

## Branch protection

Ruleset "Protect main" (id 29899619), approved by the owner: on the default branch it blocks force pushes and deletion,
for everyone, with no bypass. No required pull requests or status checks, so direct pushes and merges to `main` work
as before and CI doesn't run twice.

## Open

- #11 (YouTube Error 153 in the Interactive Video editor on macOS and Linux): not fixed.
- PR #6 follow-ups: CLI `--format` and README don't mention the ZIP export; no menu entry; the dialog doesn't remember
  the last format.
- Non-reproducible exports (random content id, `HashSet` order of root libraries), from the PR #6 review.
