
### WP-30 Exporter design (no code)

**Goal:** a design the owner can accept or change before any exporter code is written.

**Background (verified):** `/Volumes/LUCARIO/Github/h5p-export-cli` is a Node tool that exports `.h5p` to SCORM 1.2 and stand-alone HTML. It has a `--core 1.28` mode and tests. It is built on `@lumieducation/h5p-html-exporter`, `@lumieducation/h5p-server` and `simple-scorm-packager`, with vendored files under `vendor/h5p` and `vendor/scorm-client`. Its output layout per package is `<name>/SCORM/<name>.zip`, `<name>/HTML/index.html` and `<name>/HTML/index/…`.

**Steps**

1. Read `README.md` (all of it), `src/exporter.ts`, `src/core.ts`, `src/brand.ts`, `src/templates/` and `vendor/` in that repository.
2. Produce reference output: run the existing build (`node build/src/cli.js --input <copy of the four fixtures> --output <temp folder> --format both --core 1.28`). Write nothing into that repository; do not run `npm ci` or `npm run build` there. Unverified: whether its `build/` folder is up to date. If the command fails, report the error and continue with reading only.
3. Write `docs/exporter-design.md` in this repository with:
   - the exact files in each output and what each contains;
   - how core, library scripts and styles get into the HTML, and how the 1.28 styles (CSS nesting) are kept intact;
   - where the SCORM wrapper and the xAPI-to-SCORM code come from, their licences, and whether they can be reused as files;
   - the options to carry over (mastery score, max width, margins, extra CSS, language, brand colour and font) and which can wait;
   - how the Rust output will be compared with the reference: file lists and the structure of `imsmanifest.xml`, not byte equality;
   - a list of what you could not find out.
4. Propose the split into WP-31 to WP-34 with steps and "done when" for each, in the format of this guide.

**Done when** the document exists and every statement in it is marked as read from code, observed in the reference output, or assumed.

**Blocked on:** Q3 (is SCORM 2004 needed).

### WP-40 Bundling

**Goal:** a self-contained `H5P Studio.app` and `.dmg`.

**Background (verified):** `cargo tauri` is not installed and `@tauri-apps/cli` is not a dependency. `tauri.conf.json` has `bundle.targets` `app` and `dmg`, one icon (`icons/icon.png`), a file association for `h5p`, and no `resources`. `main.rs` looks for assets in `<resource dir>/assets/h5p`. `bundle.resources` accepts a list or a map from source to target path (`tauri-utils 2.9.3`).

**Steps**

1. Add `@tauri-apps/cli` (version 2) to `devDependencies` in `ui/package.json`.
2. Find out from which folder the CLI finds `crates/app-tauri/tauri.conf.json` and with which working folder it runs `beforeBuildCommand` (now `npm --prefix ../../ui run build`). Unverified; adjust the command if needed and write the working build command into `README.md`.
3. Add `"resources": { "../../assets/h5p/": "assets/h5p/" }` to `bundle`. Unverified: the exact rules for folders in this map; check the result in step 5.
4. Icons: generate the macOS icon set from `icons/icon.png` with the CLI's `icon` command and list the files in `bundle.icon`. Unverified: whether the current PNG is large enough.
5. Build. Then check and report: the `.app` contains `Contents/Resources/assets/h5p/core/js/h5p.js`; the size of the `.app` and of the `.dmg`; the app starts with `H5P_STUDIO_ASSETS_DIR` unset and the repository's `assets/` folder renamed.
6. Blocked on Q1 for anything that leaves this machine: the bundled libraries must be allowed to be redistributed.

**Needs a person:** double-click an `.h5p` file in Finder: the app opens it. Drag the `.app` to another Mac user account: it starts.

### WP-41 Signing and WP-42 other platforms

Not specified yet. WP-41 depends on Q4. WP-42 starts with a build-only CI job per platform and a list of what fails; `crates/h5p-core` has one Unix-only piece after WP-10 (the folder sync after rename).

## 4. After a package is merged

The coordinator, not the implementing agent:

1. ticks the item in `plan.md` section 4;
2. removes the fixed defects from section 3.3, or changes their text if only part was fixed;
3. replaces numbers in section 3 that the report measured anew;
4. adds defects the report found, with the next free `D` number;
5. checks the "Needs a person" list with the owner before packages that depend on it start.
