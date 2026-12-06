
### WP-13 Non-blocking I/O (D10)

**Goal:** opening a large package or uploading a large video does not freeze the window, and serving a file does not copy the library index.

**Background (verified)**

- `commands.rs`: `bootstrap_app`, `new_document`, `open_document` and `apply_preview_state` are declared without `async`, so they run on the main thread. They extract archives, create folders or write files.
- `open_document_dialog` is `async`, but calls `open_h5p` directly on the async runtime.
- `ajax_post.rs`, `handle_file_upload`: `field.bytes().await` reads the whole upload into memory (the body limit is 512 MB), then `std::fs::write`.
- `libraries.rs`, `merged_view`: builds a new `HashMap` and clones every `InstalledLibrary` on each call. It is called for every request, including each static library file.

**Steps**

1. Make the four commands `async` and run the engine call inside `tauri::async_runtime::spawn_blocking`. Do the same for the `open_h5p` call in `open_document_dialog`. `set_dirty` and `switch_library_set` only change memory and can stay as they are.
2. Upload: write the field to the target file chunk by chunk (`field.chunk().await` with `tokio::fs::File`). Afterwards read the image size from the file (the `imagesize` crate can read from a path) instead of from memory.
3. Other handlers that read files (`read_semantics`, `read_language_raw`, `list_languages`): run them in `tokio::task::spawn_blocking`.
4. Library views without cloning:
   - `LibraryStore` keeps one prepared view per library set as `Arc<HashMap<LibraryId, InstalledLibrary>>`;
   - a session without embedded libraries uses that view directly;
   - a session with embedded libraries builds its own view once (embedded libraries first, then the prepared view on top, so that installed libraries win) and keeps it; `set_library_set` rebuilds it;
   - `merged_view` returns the `Arc`.
5. Never hold a `parking_lot` lock across an `.await`. The code follows this rule today; keep it.
6. Tests:
   - twenty requests for library files at the same time all return 200;
   - an upload of a generated 50 MB file succeeds and the stored file has the same length;
   - the precedence tests from WP-02 still pass.

**Done when**

- `grep -n 'field.bytes' crates/h5p-core/src` prints nothing.
- `grep -n '^pub fn' crates/app-tauri/src/commands.rs` lists only commands that do no file work.
- All tests pass.

**Needs a person:** open the largest available `.h5p`; the window stays responsive while it opens.
