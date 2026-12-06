
### WP-02 Self-contained assets, fixtures and honest tests (D2, D3)

**Goal:** a fresh clone can get its H5P assets with scripts from this repository, and tests never pass because data was missing.

**Background (verified):** `crates/h5p-core/tests/integration_v128.rs` reads two absolute paths (lines 29–30) and returns early when they do not exist (lines 31–34). `manifest.rs` lines 54–56 look for `../Lumi_v128/assets/h5p`. The scripts `fetch-h5p-core.sh` and `sync-libraries-v128.sh` exist in `/Volumes/LUCARIO/Github/Lumi_v128/scripts`. Both compute their target as `<script dir>/../assets/h5p`, so they work unchanged from our `scripts/` folder.

**Steps**

1. Copy the two scripts into `scripts/` and keep them executable. `fetch-h5p-core.sh` needs network access (it downloads tags `1.28.0` and `moodle-1.28.2` from GitHub). `sync-libraries-v128.sh` reads `../tts/h5p_libraries/v128` by default.
2. The `classic` set has no known source yet (Q1). Until the owner answers, add `scripts/sync-libraries-classic.sh` that copies `<path>/libraries` into `assets/h5p/libraries`, with the path as first argument and `../Lumi_v128/assets/h5p` as default. Write in the script header that this is a stopgap.
3. Add `scripts/sync-fixtures.sh` that copies the four `.h5p` files from `../h5p-export-cli/test/fixtures` and `fixtures-v128` into `tests/fixtures/` at the repository root. Add `tests/fixtures/` to `.gitignore` (whether fixtures may be committed is Q2).
4. Run the scripts and report the resulting folder sizes and library counts. Expected from the review: 144 folders in `libraries`, 71 in `libraries-v128`.
5. In `manifest.rs` remove the three `Lumi_v128` candidates. Keep `H5P_STUDIO_ASSETS_DIR`, the explicit candidates, `cwd/assets/h5p` and the two paths next to the executable.
6. Create a small synthetic library set under `crates/h5p-core/tests/data/` (made-up libraries, a few hundred bytes each, committed to git):
   - `libraries/Test.Main-1.0` (runnable; depends on `Test.Dep 1.0`; editor dependency `Test.Editor 1.0`)
   - `libraries/Test.Dep-1.0`, `libraries/Test.Editor-1.0`
   - `libraries-v128/Test.Dep-1.1` and `libraries-v128/Test.Main-1.1` (depends on `Test.Dep 1.1`)
   - each with `library.json`, one `.js` file and, for the runnable ones, `semantics.json`
   - empty files `core/js/h5p.js` and `editor/scripts/h5peditor.js`, so that `H5pAssetPaths::discover` accepts the folder
7. Add a test helper that builds a `WorkspaceManager` on this data and writes a small `.h5p` into a temp folder with the `zip` crate (already a dependency of `h5p-core`).
8. Write tests on the synthetic data. They must run without any H5P assets:
   - scan counts per set
   - layer order: user overlay over `v128` over `classic` over embedded
   - exact version found; missing minor version falls back to the highest minor of the same major (current behaviour, see R3)
   - dependencies come before the libraries that need them
   - an archive with an entry named `../evil.txt` is rejected with `UnsafeArchivePath` (unverified: whether the `zip` writer lets a test create such an entry; if not, build the bytes by hand or commit a tiny archive)
   - create, `apply_editor_state`, `save_session`, re-open: main library, title and `content.json` are equal
9. Change the existing real-data test: find assets through `H5P_STUDIO_ASSETS_DIR` or `<repo>/assets/h5p` (use `env!("CARGO_MANIFEST_DIR")` to build the path; tests run with the crate folder as working directory), find fixtures in `<repo>/tests/fixtures`, mark it `#[ignore = "needs H5P assets and fixtures; run the scripts in scripts/"]`, and replace the early return with a `panic!` that names the missing path.
10. Update the Quick Start in `README.md`.

**Done when**

- `grep -rn '/Volumes/' crates ui/src scripts` prints nothing.
- With `H5P_STUDIO_ASSETS_DIR` unset and `assets/h5p/libraries` moved away, `cargo test -p h5p-core` passes and `cargo test -p h5p-core -- --ignored` fails with a message that names the missing folder. Move the folder back afterwards.
- With assets and fixtures in place, `cargo test -p h5p-core -- --include-ignored` passes.

**Stop and ask** if a script would write outside this repository.
