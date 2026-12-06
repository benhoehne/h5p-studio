
## 3. Work packages

Every package has the same parts: goal, background, steps, done when, needs a person.

### WP-01 Fix the UI entry point (D1, D19)

**Goal:** the code in `ui/src/main.ts` runs when the window opens.

**Background (verified):** `setViewMode` starts at line 124. Its body should end after line 128, but the closing lines are at the end of the file (lines 303–307). Everything in between is nested inside the `forEach` callback and never runs. `tsc` does not complain, because the file is valid TypeScript.

**Steps**

1. Cut lines 303–307 of `ui/src/main.ts` and paste them directly after line 128. Delete the blank line that is left at the end. The function must read:

   ```ts
   async function setViewMode(mode: ViewMode) {
     viewMode = mode;
     $workspace.className = `workspace mode-${mode}`;
     document.querySelectorAll<HTMLButtonElement>('.seg').forEach((btn) => {
       btn.classList.toggle('active', btn.dataset.mode === mode);
     });
     if (mode === 'preview' || mode === 'split') {
       await syncAndRefreshPreview();
     }
   }
   ```

   After the change `doNew`, `doOpenDialog`, `doOpenPath`, `doSave`, the `message` listener, `init` and the `void init()` call are at the top level of the module. Change nothing else in the file.
2. Add a check that fails the build when the application logic is missing from the bundle. Create `ui/scripts/check-bundle.mjs` (this script was written for the guide and has not been run):

   ```js
   import { readdirSync, readFileSync } from 'node:fs';

   const dir = new URL('../dist/assets/', import.meta.url);
   const js = readdirSync(dir)
     .filter((f) => f.endsWith('.js'))
     .map((f) => readFileSync(new URL(f, dir), 'utf8'))
     .join('\n');
   const missing = ['bootstrap_app', 'save_document', 'menu-action'].filter((s) => !js.includes(s));
   if (missing.length > 0) {
     console.error(`UI bundle lacks: ${missing.join(', ')}`);
     process.exit(1);
   }
   ```

   In `ui/package.json` change the build script to `"build": "tsc --noEmit && vite build && node scripts/check-bundle.mjs"`.
3. Prove the check works: run `git stash`, run the build on the old `main.ts` and confirm it fails with "UI bundle lacks"; then `git stash pop`. Report both results.
4. In `README.md`: replace `libraries-classic` with `libraries`, and replace "~15 KB" with the measured size of `ui/dist/assets/*.js` and `*.css`.
5. Build the app: `cargo build --release -p h5p-studio-app`.

**Done when**

- `npm --prefix ui run build` passes, including the bundle check.
- `grep -c bootstrap_app ui/dist/assets/*.js` prints 1 or more.
- The app builds.
- Your report states the new bundle sizes (they replace the numbers in `plan.md` section 3.2).

**Needs a person** (this is the first time the UI code runs in the real window, so expect surprises)

1. Start `./target/release/h5p-studio-app /Volumes/LUCARIO/Github/h5p-export-cli/test/fixtures-v128/TEST_M01_Guess_1.h5p`.
2. Expected: the status bar shows "Ready in … ms" and the editor pane shows the Guess the Answer form.
3. If the panes stay empty: this is risk R1 (loopback iframes blocked). Open the web inspector if available, copy the console errors into the report, and stop. Do not start other packages.
4. Press Preview, Split, Save As, and Cmd+1/2/3. Note what works and what does not.
5. Unverified: whether `window.confirm` (used before New and Open on a changed document) shows a dialog in the Tauri window on macOS.
