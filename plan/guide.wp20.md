
### WP-20 Reliable dirty tracking (D7)

**Goal:** the app knows when a document has unsaved changes. Rule: showing "changed" for an unchanged document costs one extra question; showing "unchanged" for a changed document loses work. When in doubt, the document counts as changed.

**Background (verified):** `editor_bridge.js` sends `h5p-editor-dirty` on DOM `input` and `change` events in the editor form. H5P Editor has no change event of its own. Deleting a list item, reordering, drag and drop and some widgets may fire neither event. The bridge already has a way to read the current content without validation (`editor.getLibrary()` and `editor.getParams()`, used for the preview).

**Steps**

1. Read `editor/scripts/h5peditor-editor.js` in the assets folder and find out what `getParams()` does. Unverified: whether calling it has visible effects (for example validation marks on fields). If it has, stop and report.
2. Add a message pair to the bridge: the shell sends `h5p-request-snapshot`, the bridge answers with `h5p-snapshot-response` carrying one string: `JSON.stringify({ library, params, metadata })`.
3. In the shell keep a baseline string per document:
   - after a document is loaded: ask for snapshots every 500 ms until two in a row are equal (at most 10 tries), and use that as baseline. Editor widgets may add default values while they load; the baseline must be taken after that. If the snapshots never settle, mark the document as changed and log it.
   - after a successful save: take a new baseline.
4. Authoritative check, `isDirty()`: ask for a snapshot and compare it with the baseline. If the bridge does not answer within 5 seconds, return "changed".
5. Keep the existing `input`/`change` signal for the fast `●` in the title. Add a slow check: every 3 seconds, while the window has focus, run `isDirty()` and update the title and the Rust flag (`set_dirty`) in both directions. A document that returns to its saved content becomes "unchanged" again.
6. Measure how long one snapshot takes on the largest fixture (`performance.now()` around the call in the bridge) and report it. If it takes more than 50 ms, make the slow check rarer and say so.
7. Use `isDirty()` in `doNew` and `doOpenDialog` in place of `currentDoc?.dirty`.

**Done when** the build passes and your report contains the measured snapshot time and the answer to step 1.

**Needs a person** (nothing here can be tested without the window)

1. Open a fixture. The title has no `●`.
2. For each action, check that `●` appears within about 3 seconds: type in a text field; change text in a rich-text field; add a list item; delete a list item; move a list item; change the title in the metadata dialog; upload an image.
3. Undo a change by hand (type a letter, delete it): `●` goes away.
4. Save: `●` goes away.
