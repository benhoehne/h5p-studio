# h5p-studio: notes for Claude

## Testing: local first, GitHub last

Run the tests on this machine before every push. The platforms and how to reach them are in the global notes
(`~/.claude/CLAUDE.md`) and the full guide (`/Volumes/LUCARIO/Github/LOCAL-TEST-SETUP.md`).

Why it matters here: `.github/workflows/ci.yml` runs the full matrix on macOS (billed 10×), Ubuntu 22.04 and
Windows (billed 2×). Since PR #4 (2026-12-16) it starts only for pull requests, pushes to `main` and manual starts,
so pushing a work branch costs nothing until a PR is open. Every push to an open PR and every merge to `main`
still runs it in full, so push to a PR only after the local run passes, and gather several commits into one push.
When two merges to `main` follow each other, the earlier run is superseded and can be cancelled (`gh run cancel`).

GitHub-only: `release.yml` (tag `v*`), because it signs the updater with the `TAURI_SIGNING_PRIVATE_KEY` secret.

### Local copy of the CI steps (all three platforms run and green on 2026-12-16, PR #3)

Same steps and order as `ci.yml`. **Use Rust 1.87.0** like CI (installed on the Mac, on the laptop and in the
Docker volume `h5p-rustup`). Stable (1.100) clippy fails on lints in untouched code (`ajax.rs`, `session.rs`)
that 1.87 doesn't have.

```sh
npm --prefix ui ci && npm --prefix ui run build
mkdir -p assets/h5p/core assets/h5p/editor assets/h5p/mathjax   # only if the real assets are missing
cargo +1.87.0 fmt --all -- --check
cargo +1.87.0 clippy --workspace --all-targets -- -D warnings
cargo +1.87.0 test --workspace
```

**Linux (Docker):** Docker can't bind-mount folders on external drives right now (see the guide), so
`-v "$PWD":/src` fails for this repo. Stream the code in with tar instead. Image `h5pstudio-arm-build` (arm64, Ubuntu 24.04, WebKit2GTK 4.1 dev
packages) has no Node, so build `ui/dist` on the Mac first:

```sh
{ git archive --format=tar HEAD; COPYFILE_DISABLE=1 tar --no-xattrs -cf - ui/dist assets/h5p/core assets/h5p/editor assets/h5p/mathjax; } \
| docker run --rm -i -v h5p-rustup:/root/.rustup -v cargo-registry-h5p:/root/.cargo/registry \
    -v h5p-target:/target -e CARGO_TARGET_DIR=/target h5pstudio-arm-build bash -c \
  'set -e; mkdir -p /src && tar -xif - -C /src && cd /src && cargo +1.87.0 clippy --workspace --all-targets -- -D warnings && cargo +1.87.0 test --workspace'
```

`h5pstudio-linux` (amd64, an installed `.deb`) is for GUI smoke tests of a release package, not the test suite.

**Windows:** copy and run as in the guide (project folder `h5p-studio`). `git archive` carries only tracked files,
so after it stream the gitignored real assets the same way with tar (`COPYFILE_DISABLE=1 tar --no-xattrs -cf -
assets/h5p/core assets/h5p/editor assets/h5p/mathjax`). The Windows machine has Node, so it builds the UI itself:
chain `call npm --prefix ui ci`, `call npm --prefix ui run build`, then the two `cargo +1.87.0` commands (`call`
is needed for npm inside `cmd /c` chains). The first run with Rust 1.87 took about 3½ minutes.

### Real-asset tests (`#[ignore]`d)

The tests that need the real H5P assets and `tests/fixtures/` (gitignored, filled by the scripts in `scripts/`)
are `#[ignore]`d. CI never runs them. Run `cargo +1.87.0 test --workspace --no-fail-fast -- --ignored` when a
change touches packages, the server or export. Known failures **on `main`** as of 2026-12-16, not caused by
current work:

- `smoke_question_set_v128` / `_classic`: round trip drops `H5P.TrueFalse-1.8` from `preloadedDependencies`.
- `export_all_four_real_fixtures_to_html_and_scorm12_…`: `TEST_M01_SlideDeck.h5p` keeps an unresolved
  `../fonts/` `url()` in the HTML.

Also fails, because of the local assets rather than the code: `round_trip_real_v128_package_and_http_routes`
expects ≥ 150 bundled v128 libraries, and this Mac has 146 (`assets/h5p/libraries-v128`). With the threshold
lowered locally, the rest of it passed on the PR #3 branch.
