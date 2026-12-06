
### WP-11 Unused media pruning on save

**Goal:** media files that the content no longer uses are left out of the saved `.h5p`.

**Background:** when an author replaces or deletes an image, the old file stays in the session's `content/` folder and is written into every later save. The rule below is deliberately cautious: leaving a used file out breaks the content, keeping an unused file only costs space.

**Steps**

1. In `package.rs` add a function that decides which files under `content/` to keep:
   - collect every string value in `content.json`, at any depth;
   - keep `content.json` itself;
   - keep every file that sits directly in `content/`;
   - keep a file in a subfolder when its path relative to `content/` (with `/` as separator) is contained in at least one collected string;
   - everything else is left out.
2. Pass the result to the code that writes `content/` into the archive. Do not delete anything from the work folder: the author may undo the edit, and the editor would then refer to the file again.
3. Log one `tracing::info!` line per save with the number of files left out and their paths.
4. Tests on synthetic data:
   - a package with one referenced image saves with that image;
   - after the reference is removed from the params, the saved archive does not contain the image and the work folder still does;
   - a file whose path appears inside a longer string (for example inside HTML text) is kept.
5. Test on real fixtures (`#[ignore]`): opening and saving each fixture unchanged leaves out zero files. If a file is left out, list it in your report and stop. It means some content type refers to files in a way this rule does not see.

**Done when** the tests pass and the report states, per fixture, the number of files in `content/` before and after the save.

**Not part of this package:** removing unused libraries from the archive, or cleaning the `tmp/` folder.
