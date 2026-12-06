
### WP-15 Localization and manifest cleanup (D12, D13)

**Goal:** the editor interface can be shown in German (and in any other language the editor ships), and the asset manifest is the only place that lists core and editor files.

**Background (verified)**

- `assets/h5p/editor/language/` has 30 files, among them `de.js`, `en.js`, `pt-br.js`.
- `core-1.28.toml` lists `language/en.js` in `editor_scripts`. `render.rs` adds `/h5p/editor/language/en.js` to the host page by hand.
- `editor_host_scripts` in the manifest is never read. `render.rs` hard-codes `scripts/h5peditor-editor.js`. The manifest also lists `scripts/h5peditor-init.js`, which the app does not load, because `editor_bridge.js` does that job.
- The player and editor strings in `defaults.rs` (`default_client_l10n`, copyright and metadata semantics) are English only. German versions of these strings are not part of the H5P core repository (Q5).

**Steps**

1. Language choice in `render_editor`: take `lang` from the query. Try `language/<lang>.js` in lower case, then the part before `-`, then `en`. Use the file that exists.
2. Remove `language/en.js` from `editor_scripts` in the TOML. Insert the chosen language file in code at the same position it has today (directly after `scripts/h5peditor.js`), and use the same file for the host page.
3. Set `H5PIntegration.editor.language` to the language that was actually chosen.
4. Host scripts: read `editor_host_scripts` from the manifest in `render_editor`. Remove `scripts/h5peditor-init.js` from the TOML and add a comment that `editor_bridge.js` replaces it.
5. `ui/src/main.ts`: add `&lang=<code>` to the editor URL, with `navigator.language` as the value. A setting for it comes with WP-24.
6. Core strings: change the three functions in `defaults.rs` to take a language code. They look for `assets/h5p/l10n/<lang>.json` (keys: `client`, `copyrightSemantics`, `metadataSemantics`) and fall back to the built-in English values. Add the loader and its tests. Do not write the German file: its source is the owner's decision (Q5).
7. Update `manifest_loads_core_128` and add tests: `lang=de` puts `language/de.js` into the page and into `editor.assets.js`; `lang=xx` falls back to `en.js`; `lang=pt-BR` picks `pt-br.js`.

**Done when** the tests pass, and `grep -n 'language/en.js\|h5peditor-editor.js' crates/h5p-core/src` prints nothing.

**Needs a person:** with the system language set to German, the editor buttons and field hints are German. Content-type labels come from each library's own `language/de.json` and may be missing for some libraries.

### WP-16 Library upload and local install (D16, D17)

**Goal:** an author can add a content type the app does not ship, by uploading an `.h5p` file in the editor's "Upload" tab.

**Background**

- Verified in `h5p-hub-client.js`: the upload posts a form with the fields `h5p` (the file) and `contentId` to `action=library-upload` and reads `data` from the answer.
- From memory of the H5P PHP code, not checked: the answer is `{ "success": true, "data": { "h5p": <h5p.json>, "content": <content.json>, "contentTypes": <content type cache> } }`, and the uploaded content replaces what is in the editor. Check this against `h5peditor-ajax.class.php` in `h5p/h5p-editor-php-library` (tag `moodle-1.28.2`) before you write code.
- `extract_h5p_package` has no limits on entry count or size. `WorkspaceManager.libraries` is an `Arc<LibraryStore>` that cannot change after start.

**Steps**

1. Write a one-page note first and send it to the coordinator: the exact request and answer, where the uploaded media files go so that the editor can show them, and what happens to the content that is open. Wait for a go-ahead.
2. Add limits to extraction, as constants in one place: entries, bytes per file, bytes in total. Proposed values: 20,000 entries, 1 GB per file, 2 GB in total. Exceeding a limit is `H5pError::InvalidPackage` with the limit in the message. These limits apply to opening documents too.
3. Install: for each library folder in the upload, check that `library.json` parses and that the folder name equals `<machineName>-<major>.<minor>`. Skip a library when the same version with the same or a higher patch version is already available. Otherwise copy it to `<user libraries>/.<name>.<uuid>.tmp` and rename it to `<user libraries>/<name>`.
4. Make the library index replaceable (`RwLock<Arc<LibraryStore>>` with `parking_lot`, which is already a dependency) and rescan the user folder after an install.
5. Answer `library-install` and `get-content` with a clear JSON error ("not available offline") instead of the generic "Unsupported POST action".
6. Tests: an upload with one new library installs it and the content-type cache lists it; an upload over a limit is rejected and leaves nothing in the user folder; a folder whose name does not match its `library.json` is rejected; an interrupted install (simulate by failing before the rename) leaves no visible library folder.

**Not part of this package:** libraries with an `addTo` entry. Neither library set has one. If the uploaded library has one, log a warning and write in your report what it asked for.

**Needs a person:** upload an `.h5p` of a content type that is not bundled; it appears in the content-type list and can be edited and saved.
