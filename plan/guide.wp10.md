
### WP-10 Save integrity (D4, D5, D6)

**Goal:** a save writes everything the content refers to, or fails with a message that names what is missing. A failed save leaves the previous file untouched.

**Background (verified)**

- `package.rs`, `add_dir_to_zip`: `WalkDir::new(src_dir).into_iter().filter_map(|e| e.ok())` drops entries that cannot be read.
- `session.rs`, `promote_tmp_files`: when the uploaded file is missing, the path is still rewritten without `#tmp`. When the path contains `..`, the entry is skipped without a message.
- `libraries.rs`, `visit_deps`: returns silently when a library is not found.
- `write_h5p_package_atomic`: writes to `.<name>.<uuid>.tmp`, calls `sync_all()`, then `rename`. The parent folder is not synced. When `rename` fails, the temp file stays.
- `apply_editor_state` is used by Save and by the preview refresh (`apply_preview_state`).

**Steps**

1. `add_dir_to_zip`: turn a walk error into `H5pError::SaveFailed` that contains the path. Keep the rule that names starting with `.` are left out, and say so in a comment.
2. `promote_tmp_files`: when a path ends in `#tmp` and the file exists neither in `tmp/` nor in `content/`, return `H5pError::SaveFailed("Uploaded file is missing: <path>")`. Do the same for a path with `..`. (A file can already be in `content/` because an earlier preview refresh copied it there while the editor still holds the `#tmp` path. That case is fine.)
3. `find_libraries_in_params`: count an object as a library reference only when it has a string `library` and a `params` key. This is how H5P stores sub-content, and it avoids treating an unrelated text field called `library` as a reference.
4. `LibraryStore::collect_dependencies`: also return the ids that could not be resolved, for example as `(Vec<InstalledLibrary>, Vec<LibraryId>)`. Callers:
   - `save_session`: when the list is not empty, fail with `H5pError::LibraryNotFound` listing all ids.
   - `render_player`, `handle_get_library`, `apply_editor_state`: keep going, and log each missing id with `tracing::warn!`.
5. `write_h5p_package_atomic`, before the `rename`: open the temp file with `ZipArchive`, check that `h5p.json` and `content/content.json` are present and that the number of entries equals the number written. On mismatch remove the temp file and fail.
6. After a successful `rename`, sync the parent folder (`File::open(parent)?.sync_all()`), inside `#[cfg(unix)]`. When `rename` fails, remove the temp file and return the error.
7. Tests on the synthetic data from WP-02:
   - content refers to `images/x.png#tmp` and no such file exists: the save fails, the message contains the path, and the target file has the same bytes as before;
   - content refers to `Test.Missing 1.0` (with a `params` key): the save fails and the message contains `Test.Missing-1.0`;
   - an object with `library` but without `params` does not fail the save;
   - the target path is an existing folder: the save fails, and no file ending in `.tmp` is left in the parent folder;
   - Unix only: a file in `content/` with permission `000` fails the save (skip the test when running as root).

**Done when** the tests above pass and `cargo test -p h5p-core -- --include-ignored` still passes for all fixtures.

**Trade-off to state in your report:** a package that refers to a library the app does not have can no longer be saved. Before this change it was saved without that library. If the smoke tests (WP-04) show that one of the real fixtures now fails to save, stop and report which library is missing instead of loosening the rule.
