import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { baselineAfterReading } from './baseline';
import { LivePreview } from './live-preview';
import { syncPreview } from './preview-sync';
import { recoveredStatus, startStatus } from './status';

type LibrarySet = 'v128' | 'classic';
type ViewMode = 'edit' | 'preview' | 'split';

interface DocumentSummary {
  sessionId: string;
  title: string;
  mainLibrary: string | null;
  sourcePath: string | null;
  librarySet: LibrarySet;
  dirty: boolean;
  libraryCount: number;
  hasV128: boolean;
}

type LibraryImportPolicy = 'ask' | 'auto' | 'never';

/** Set from the app at start (`OFFICIAL_HUB_URL` in h5p-core). */
let officialHubUrl = '';

interface AppSettings {
  librarySet: LibrarySet;
  defaultViewMode: ViewMode;
  editorWidth: string;
  editorLanguage: string;
  libraryImportPolicy: LibraryImportPolicy;
  hubUrl: string;
  autoCheckUpdates: boolean;
  splitRatio: number;
}

interface InstalledLibraryInfo {
  folderName: string;
  machineName: string;
  title: string;
  majorVersion: number;
  minorVersion: number;
  patchVersion: number;
  runnable: boolean;
  isUserInstalled: boolean;
}

let appSettings: AppSettings = {
  librarySet: 'v128',
  defaultViewMode: 'edit',
  editorWidth: '1240px',
  editorLanguage: 'auto',
  libraryImportPolicy: 'ask',
  hubUrl: '',
  autoCheckUpdates: true,
  splitRatio: 0.5,
};
const checkedLibrarySessions = new Set<string>();

interface BootstrapResponse {
  serverUrl: string;
  document: DocumentSummary;
  settings: AppSettings;
  officialHubUrl: string;
  openError: string | null;
}

interface SavePayload {
  mainLibrary: string;
  params: unknown;
  metadata: unknown;
}

let serverUrl = '';
let currentDoc: DocumentSummary | null = null;
let viewMode: ViewMode = 'edit';
let reqCounter = 0;
let baselineSnapshot: string | null = null;
let baselineFailed = false;
let baselineGeneration = 0;

interface SnapshotResult {
  snapshot: string;
  ready: boolean;
  durationMs: number;
}

const pendingRequests = new Map<
  number,
  { resolve: (p: SavePayload) => void; reject: (e: Error) => void }
>();
const pendingSnapshots = new Map<
  number,
  { resolve: (s: SnapshotResult) => void; reject: (e: Error) => void }
>();

const $workspace = document.getElementById('workspace') as HTMLElement;
const $frameEditor = document.getElementById('frame-editor') as HTMLIFrameElement;
const $framePreview = document.getElementById('frame-preview') as HTMLIFrameElement;
const $statusFile = document.getElementById('status-file') as HTMLElement;
const $statusMsg = document.getElementById('status-msg') as HTMLElement;
const $statusMeta = document.getElementById('status-meta') as HTMLElement;
const $selWidth = document.getElementById('sel-width') as HTMLSelectElement;
const $splitDivider = document.getElementById('split-divider') as HTMLElement;
const $btnToggleXapi = document.getElementById('btn-toggle-xapi') as HTMLButtonElement;
const $xapiCount = document.getElementById('xapi-count') as HTMLElement;
const $xapiPanel = document.getElementById('xapi-panel') as HTMLElement;
const $xapiList = document.getElementById('xapi-list') as HTMLElement;

let xapiEventCount = 0;

function clearXapiLog() {
  xapiEventCount = 0;
  $xapiCount.textContent = '0';
  $xapiList.innerHTML =
    '<div class="xapi-empty">Interact with the preview to inspect live xAPI statements.</div>';
}

function appendXapiEvent(timestamp: number, statement: unknown) {
  if (xapiEventCount === 0) {
    $xapiList.innerHTML = '';
  }
  xapiEventCount += 1;
  $xapiCount.textContent = String(xapiEventCount);

  const stmt = (statement && typeof statement === 'object' ? statement : {}) as Record<
    string,
    unknown
  >;
  const verbObj = (stmt.verb && typeof stmt.verb === 'object' ? stmt.verb : {}) as Record<
    string,
    unknown
  >;
  const verbDisplay = (
    verbObj.display && typeof verbObj.display === 'object' ? verbObj.display : {}
  ) as Record<string, string>;
  const verbId = typeof verbObj.id === 'string' ? verbObj.id : '';
  const verbLabel =
    verbDisplay['en-US'] ||
    verbDisplay.en ||
    Object.values(verbDisplay)[0] ||
    verbId.split('/').pop() ||
    'event';

  const obj = (stmt.object && typeof stmt.object === 'object' ? stmt.object : {}) as Record<
    string,
    unknown
  >;
  const def = (obj.definition && typeof obj.definition === 'object'
    ? obj.definition
    : {}) as Record<string, unknown>;
  const nameMap = (def.name && typeof def.name === 'object' ? def.name : {}) as Record<
    string,
    string
  >;
  const objName =
    nameMap['en-US'] ||
    nameMap.en ||
    Object.values(nameMap)[0] ||
    (typeof obj.id === 'string' ? obj.id : '');

  const res = (stmt.result && typeof stmt.result === 'object' ? stmt.result : null) as Record<
    string,
    unknown
  > | null;
  const resultParts: string[] = [];
  if (res) {
    const score = (res.score && typeof res.score === 'object' ? res.score : null) as Record<
      string,
      number
    > | null;
    if (score && typeof score.raw === 'number') {
      resultParts.push(
        typeof score.max === 'number' ? `score ${score.raw}/${score.max}` : `score ${score.raw}`
      );
    }
    if (typeof res.completion === 'boolean') {
      resultParts.push(res.completion ? 'completed' : 'incomplete');
    }
    if (typeof res.success === 'boolean') {
      resultParts.push(res.success ? 'passed' : 'failed');
    }
  }

  const dt = new Date(timestamp || Date.now());
  const timeText = dt.toTimeString().slice(0, 8) + '.' + String(dt.getMilliseconds()).padStart(3, '0');

  const item = document.createElement('div');
  item.className = 'xapi-item';

  const row = document.createElement('div');
  row.className = 'xapi-row';

  const timeEl = document.createElement('span');
  timeEl.className = 'xapi-time';
  timeEl.textContent = timeText;
  row.appendChild(timeEl);

  const verbEl = document.createElement('span');
  verbEl.className = 'xapi-verb';
  verbEl.textContent = verbLabel;
  row.appendChild(verbEl);

  if (resultParts.length > 0) {
    const resEl = document.createElement('span');
    resEl.className = 'xapi-result';
    resEl.textContent = resultParts.join(' · ');
    row.appendChild(resEl);
  }

  if (objName) {
    const objEl = document.createElement('span');
    objEl.className = 'xapi-object';
    objEl.textContent = objName;
    row.appendChild(objEl);
  }

  item.appendChild(row);

  const details = document.createElement('details');
  details.className = 'xapi-details';
  const summary = document.createElement('summary');
  summary.textContent = 'Statement JSON';
  const pre = document.createElement('pre');
  pre.textContent = JSON.stringify(statement, null, 2);
  details.appendChild(summary);
  details.appendChild(pre);
  item.appendChild(details);

  $xapiList.prepend(item);
  while ($xapiList.children.length > 200) {
    $xapiList.lastElementChild?.remove();
  }
}

function setStatus(msg: string, kind: '' | 'ok' | 'err' = '') {
  $statusMsg.textContent = msg;
  $statusMsg.title = msg;
  $statusMsg.className = `status-msg ${kind}`.trim();
}

async function updateChrome() {
  if (!currentDoc) return;
  const dot = currentDoc.dirty ? '● ' : '';
  const name = currentDoc.sourcePath
    ? currentDoc.sourcePath.split('/').pop() ?? currentDoc.title
    : currentDoc.title || 'Untitled H5P';
  $statusFile.textContent = `${dot}${currentDoc.sourcePath ?? name}`;
  $statusMeta.textContent = `${currentDoc.mainLibrary ?? 'New content'} · Core 1.28 (${currentDoc.libraryCount} libs)`;
  try {
    await getCurrentWindow().setTitle(`${dot}${name} — H5P Studio`);
  } catch {
    // Ignore outside Tauri window
  }
}

function currentUiLang(): string {
  const chosen = appSettings.editorLanguage || 'auto';
  const lang = chosen === 'auto' ? navigator.language || 'en' : chosen;
  return encodeURIComponent(lang);
}

async function checkSessionLibraryUpdates(sessionId: string) {
  if (checkedLibrarySessions.has(sessionId)) return;
  checkedLibrarySessions.add(sessionId);

  try {
    const count = await invoke<number>('offer_document_libraries');
    if (count > 0 && currentDoc && currentDoc.sessionId === sessionId) {
      setStatus(
        `Installed/updated ${count} ${count === 1 ? 'library' : 'libraries'} into H5P Studio`,
        'ok'
      );
      await reloadSessionFrames();
    }
  } catch (err) {
    if (currentDoc?.sessionId !== sessionId) return;
    setStatus(
      `Libraries of the document not installed: ${err instanceof Error ? err.message : String(err)}`,
      'err'
    );
  }
}

function applySplitRatio(ratio: number) {
  const clamped = Math.max(0.25, Math.min(0.75, ratio));
  $workspace.style.setProperty('--split-left', `${(clamped * 100).toFixed(2)}%`);
  return clamped;
}

const AUTOSAVE_INTERVAL_MS = 30_000;

interface RecoverableSession {
  id: string;
  sourcePath: string | null;
  librarySet: LibrarySet;
  dirty: boolean;
  title: string;
  mainLibrary: string | null;
  updatedAtMs: number;
}

function currentUiWidth(): string {
  return encodeURIComponent($selWidth?.value || appSettings.editorWidth || '1240px');
}

function applyCanvasWidth(width: string) {
  const val = width || '1240px';
  $workspace.style.setProperty('--canvas-max-width', val);
  $workspace.classList.toggle('canvas-full', val === '100%');
  $framePreview.contentWindow?.postMessage({ type: 'h5p-set-width', width: '100%' }, '*');
}

function loadSessionFrames(doc: DocumentSummary) {
  currentDoc = doc;
  baselineSnapshot = null;
  baselineFailed = doc.dirty;
  baselineGeneration += 1;
  livePreview.reset();
  clearXapiLog();
  const bust = Date.now();
  const lang = currentUiLang();
  const width = currentUiWidth();
  $frameEditor.src = `${serverUrl}/view/editor/${doc.sessionId}?t=${bust}&lang=${lang}&width=${width}`;
  if (viewMode !== 'edit') {
    $framePreview.src = `${serverUrl}/view/player/${doc.sessionId}?t=${bust}&lang=${lang}&width=${width}`;
  } else {
    $framePreview.src = 'about:blank';
  }
  void updateChrome();
  if (doc.sourcePath) {
    void checkSessionLibraryUpdates(doc.sessionId);
  }
}

/** Loads the open document into the frames again, with the changes not saved yet. */
async function reloadSessionFrames() {
  await livePreview.exclusive(async () => {
    if (!currentDoc) return;
    if (await isDirty()) {
      await applyEditorContent(await requestEditorContent(false, true));
    }
    loadSessionFrames(currentDoc);
  });
}

function setDirtyState(dirty: boolean) {
  if (!currentDoc || currentDoc.dirty === dirty) return;
  currentDoc.dirty = dirty;
  void invoke('set_dirty', { dirty });
  void updateChrome();
}

function requestEditorSnapshot(timeoutMs = 5000): Promise<SnapshotResult> {
  return new Promise((resolve, reject) => {
    const win = $frameEditor.contentWindow;
    if (!win) {
      reject(new Error('Editor frame not ready'));
      return;
    }
    const requestId = ++reqCounter;
    const timer = window.setTimeout(() => {
      pendingSnapshots.delete(requestId);
      reject(new Error('Timed out waiting for editor snapshot'));
    }, timeoutMs);

    pendingSnapshots.set(requestId, {
      resolve: (snap) => {
        window.clearTimeout(timer);
        resolve(snap);
      },
      reject: (err) => {
        window.clearTimeout(timer);
        reject(err);
      },
    });
    win.postMessage({ type: 'h5p-request-snapshot', requestId }, '*');
  });
}

async function settleBaseline(gen: number) {
  let prev: string | null = null;
  for (let attempt = 0; attempt < 10; attempt++) {
    await new Promise((r) => window.setTimeout(r, 500));
    if (gen !== baselineGeneration || !currentDoc) return;
    try {
      const res = await requestEditorSnapshot(2500);
      if (gen !== baselineGeneration || !currentDoc) return;
      if (res.ready && prev !== null && res.snapshot === prev) {
        baselineSnapshot = res.snapshot;
        baselineFailed = false;
        setDirtyState(false);
        return;
      }
      prev = res.ready ? res.snapshot : null;
    } catch {
      prev = null;
    }
  }
  if (gen === baselineGeneration && currentDoc) {
    console.warn('Editor snapshot did not settle within 10 attempts; marking document dirty');
    baselineSnapshot = null;
    baselineFailed = true;
    setDirtyState(true);
  }
}

async function captureBaselineNow() {
  try {
    const res = await requestEditorSnapshot(5000);
    baselineSnapshot = res.snapshot;
    baselineFailed = false;
    setDirtyState(false);
  } catch {
    baselineSnapshot = null;
    baselineFailed = true;
  }
}

async function isDirty(): Promise<boolean> {
  if (!currentDoc) return false;
  if (baselineFailed) return true;
  if (baselineSnapshot === null) return currentDoc.dirty;
  try {
    const res = await requestEditorSnapshot(5000);
    return res.snapshot !== baselineSnapshot;
  } catch {
    return true;
  }
}

/** The app counts a session as changed once it got content. Corrects that if nothing was edited. */
async function reportDirtyState() {
  const doc = currentDoc;
  const dirty = await isDirty();
  if (!doc || doc !== currentDoc) return;
  doc.dirty = dirty;
  await invoke('set_dirty', { dirty });
  void updateChrome();
}

/**
 * `commit` also takes over the text of the field the cursor is in. For actions of the user only: in
 * the background it would interfere with typing. `includeOpen` puts that text into the answer alone
 * and leaves the editor as it is.
 */
function requestEditorContent(
  strict: boolean,
  commit: boolean,
  includeOpen = false
): Promise<SavePayload> {
  return new Promise((resolve, reject) => {
    const win = $frameEditor.contentWindow;
    if (!win) {
      reject(new Error('Editor frame not ready'));
      return;
    }
    const requestId = ++reqCounter;
    const timer = window.setTimeout(() => {
      pendingRequests.delete(requestId);
      reject(new Error('Timed out waiting for H5P Editor response'));
    }, 10000);

    pendingRequests.set(requestId, {
      resolve: (payload) => {
        window.clearTimeout(timer);
        resolve(payload);
      },
      reject: (err) => {
        window.clearTimeout(timer);
        reject(err);
      },
    });
    win.postMessage({ type: 'h5p-request-content', requestId, strict, commit, includeOpen }, '*');
  });
}

async function applyEditorContent(payload: SavePayload) {
  currentDoc = await invoke<DocumentSummary>('apply_preview_state', { payload });
  void updateChrome();
}

function loadPreviewFrame() {
  if (!currentDoc) return;
  $framePreview.src = `${serverUrl}/view/player/${currentDoc.sessionId}?t=${Date.now()}&lang=${currentUiLang()}&width=${currentUiWidth()}`;
}

const LIVE_PREVIEW_INTERVAL_MS = 700;

const livePreview = new LivePreview<SavePayload>(
  () => requestEditorContent(false, false),
  async (payload) => {
    await applyEditorContent(payload);
    loadPreviewFrame();
  }
);

/** False if the editor's content could not be taken over; the status line then says why. */
async function syncAndRefreshPreview(): Promise<boolean> {
  if (!currentDoc) return true;
  return livePreview.exclusive(async () => {
    const problem = await syncPreview<SavePayload>({
      read: () => requestEditorContent(false, true),
      apply: applyEditorContent,
      shown: (payload) => livePreview.shown(payload),
      load: loadPreviewFrame,
    });
    if (problem) setStatus(`The preview does not show the latest changes: ${problem}`, 'err');
    return !problem;
  });
}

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

async function guardUnsaved(): Promise<boolean> {
  if (!(await isDirty())) return true;
  const title = currentDoc?.title?.trim() || 'Untitled H5P';
  const choice = await invoke<'save' | 'discard' | 'cancel'>('confirm_unsaved', { title });
  if (choice === 'discard') return true;
  if (choice === 'save') return await doSave(false);
  return false;
}

function doSave(forceSaveAs = false): Promise<boolean> {
  return livePreview.exclusive(() => saveDocument(forceSaveAs));
}

async function saveDocument(forceSaveAs: boolean): Promise<boolean> {
  if (!currentDoc) return false;
  try {
    setStatus('Saving…');
    const payload = await requestEditorContent(true, true);
    const t0 = performance.now();
    let saved: DocumentSummary | null;
    if (forceSaveAs || !currentDoc.sourcePath) {
      const title =
        (payload.metadata as { title?: string } | null)?.title || currentDoc.title || 'untitled';
      saved = await invoke<DocumentSummary | null>('save_document_as_dialog', {
        payload,
        suggestedName: title,
      });
    } else {
      saved = await invoke<DocumentSummary>('save_document', { payload });
    }
    if (saved) {
      currentDoc = saved;
      void updateChrome();
      await captureBaselineNow();
      setStatus(`Saved atomically in ${Math.round(performance.now() - t0)} ms`, 'ok');
      return true;
    } else {
      setStatus('Save canceled');
      return false;
    }
  } catch (err) {
    setStatus(`Save failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
    return false;
  }
}

window.addEventListener('message', (ev) => {
  const msg = ev.data;
  if (!msg || typeof msg !== 'object') return;
  if (ev.source === $framePreview.contentWindow && msg.type === 'h5p-xapi-event') {
    appendXapiEvent(typeof msg.timestamp === 'number' ? msg.timestamp : Date.now(), msg.statement);
    return;
  }
  if (
    ev.source === $framePreview.contentWindow &&
    msg.type === 'h5p-open-external' &&
    typeof msg.url === 'string'
  ) {
    void invoke('open_external_url', { url: msg.url }).catch((err) => {
      setStatus(`Could not open link: ${err instanceof Error ? err.message : String(err)}`, 'err');
    });
    return;
  }
  if (ev.source !== $frameEditor.contentWindow) return;
  if (msg.type === 'h5p-editor-ready') {
    applyCanvasWidth($selWidth.value);
    if (!baselineFailed) {
      void settleBaseline(baselineGeneration);
    }
    return;
  }
  if (msg.type === 'h5p-editor-dirty') {
    setDirtyState(true);
    return;
  }
  if (msg.type === 'h5p-snapshot-response') {
    const waiter = pendingSnapshots.get(msg.requestId);
    if (!waiter) return;
    pendingSnapshots.delete(msg.requestId);
    if (msg.ok) {
      waiter.resolve({
        snapshot: msg.snapshot,
        ready: Boolean(msg.ready),
        durationMs: typeof msg.durationMs === 'number' ? msg.durationMs : 0,
      });
    } else {
      waiter.reject(new Error(msg.error || 'Could not capture editor snapshot'));
    }
    return;
  }
  if (msg.type === 'h5p-content-response') {
    const waiter = pendingRequests.get(msg.requestId);
    if (!waiter) return;
    pendingRequests.delete(msg.requestId);
    baselineSnapshot = baselineAfterReading(baselineSnapshot, msg);
    if (msg.ok) {
      waiter.resolve({
        mainLibrary: msg.mainLibrary,
        params: msg.params,
        metadata: msg.metadata,
      });
    } else {
      waiter.reject(new Error(msg.error || 'Could not extract editor content'));
    }
  }
});

interface ExportSummary {
  outputPath: string;
  mediaFilesCount: number;
  htmlBytes: number;
}

const $exportDialog = document.getElementById('export-dialog') as HTMLDialogElement;
const $exportForm = document.getElementById('export-form') as HTMLFormElement;
const $expFormat = document.getElementById('exp-format') as HTMLSelectElement;
const $expMasteryWrap = document.getElementById('exp-mastery-wrap') as HTMLElement;
const $expMastery = document.getElementById('exp-mastery') as HTMLInputElement;
const $expLang = document.getElementById('exp-lang') as HTMLSelectElement;
const $expMaxWidth = document.getElementById('exp-maxwidth') as HTMLInputElement;
const $expMarginX = document.getElementById('exp-marginx') as HTMLInputElement;
const $expMarginY = document.getElementById('exp-marginy') as HTMLInputElement;
const $expUseBrand = document.getElementById('exp-use-brand') as HTMLInputElement;
const $expBrandColor = document.getElementById('exp-brand-color') as HTMLInputElement;
const $expBrandFont = document.getElementById('exp-brand-font') as HTMLInputElement;
const $expShowRights = document.getElementById('exp-show-rights') as HTMLInputElement;
const $expEmbedWrap = document.getElementById('exp-embed-wrap') as HTMLElement;
const $expShowEmbed = document.getElementById('exp-show-embed') as HTMLInputElement;
const $expExtraCss = document.getElementById('exp-extra-css') as HTMLTextAreaElement;

const $settingsDialog = document.getElementById('settings-dialog') as HTMLDialogElement;
const $setDefaultMode = document.getElementById('set-default-mode') as HTMLSelectElement;
const $setDefaultWidth = document.getElementById('set-default-width') as HTMLSelectElement;
const $setDefaultLang = document.getElementById('set-default-lang') as HTMLSelectElement;
const $setLibPolicy = document.getElementById('set-lib-policy') as HTMLSelectElement;
const $setAutoUpdates = document.getElementById('set-auto-updates') as HTMLInputElement;
const $setHubMode = document.getElementById('set-hub-mode') as HTMLSelectElement;
const $hubCustomRow = document.getElementById('hub-custom-row') as HTMLElement;
const $setHubUrl = document.getElementById('set-hub-url') as HTMLInputElement;
const $hubStatus = document.getElementById('hub-status') as HTMLElement;
const $btnHubSync = document.getElementById('btn-hub-sync') as HTMLButtonElement;
const $libSearch = document.getElementById('lib-search') as HTMLInputElement;
const $libSummary = document.getElementById('lib-summary') as HTMLElement;
const $libList = document.getElementById('lib-list') as HTMLElement;

let installedLibrariesCache: InstalledLibraryInfo[] = [];

function renderLibrariesList() {
  const q = $libSearch.value.trim().toLowerCase();
  const filtered = q
    ? installedLibrariesCache.filter(
        (l) =>
          l.title.toLowerCase().includes(q) ||
          l.machineName.toLowerCase().includes(q) ||
          l.folderName.toLowerCase().includes(q)
      )
    : installedLibrariesCache;
  const userCount = installedLibrariesCache.filter((l) => l.isUserInstalled).length;
  $libSummary.textContent = `${installedLibrariesCache.length} installed (${userCount} user-installed / overrides)${q ? ` · showing ${filtered.length}` : ''}`;

  $libList.innerHTML = '';
  if (filtered.length === 0) {
    const empty = document.createElement('div');
    empty.className = 'xapi-empty';
    empty.textContent = 'No libraries match your filter.';
    $libList.appendChild(empty);
    return;
  }

  for (const lib of filtered) {
    const row = document.createElement('div');
    row.className = 'lib-row';

    const info = document.createElement('div');
    info.className = 'lib-info';
    const title = document.createElement('div');
    title.className = 'lib-title';
    title.textContent = lib.title;
    const meta = document.createElement('div');
    meta.className = 'lib-meta';
    meta.textContent = `${lib.machineName} · v${lib.majorVersion}.${lib.minorVersion}.${lib.patchVersion}`;
    info.append(title, meta);

    const right = document.createElement('div');
    right.className = 'lib-right';
    const badge = document.createElement('span');
    badge.className = `badge ${lib.isUserInstalled ? 'badge-user' : 'badge-bundled'}`;
    badge.textContent = lib.isUserInstalled ? 'User' : 'Bundled';
    right.appendChild(badge);

    if (lib.isUserInstalled) {
      const del = document.createElement('button');
      del.type = 'button';
      del.className = 'btn small danger';
      del.textContent = 'Delete';
      del.addEventListener('click', async () => {
        try {
          const deleted = await invoke<boolean>('delete_installed_library', {
            folderName: lib.folderName,
          });
          if (deleted) {
            setStatus(`Deleted library ${lib.folderName}`, 'ok');
            await refreshInstalledLibraries();
          }
        } catch (err) {
          setStatus(`Delete failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
        }
      });
      right.appendChild(del);
    }

    row.append(info, right);
    $libList.appendChild(row);
  }
}

async function refreshInstalledLibraries() {
  try {
    installedLibrariesCache = await invoke<InstalledLibraryInfo[]>('list_installed_libraries');
    renderLibrariesList();
  } catch (err) {
    $libSummary.textContent = `Failed to load libraries: ${err instanceof Error ? err.message : String(err)}`;
  }
}

function setSettingsTab(tab: 'general' | 'libraries') {
  document.querySelectorAll<HTMLButtonElement>('#settings-dialog .tab-btn').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.tab === tab);
  });
  (document.getElementById('tab-general') as HTMLElement).hidden = tab !== 'general';
  (document.getElementById('tab-libraries') as HTMLElement).hidden = tab !== 'libraries';
  if (tab === 'libraries') {
    void refreshInstalledLibraries();
  }
}

function setHubStatus(msg: string, kind: '' | 'ok' | 'err' = '') {
  $hubStatus.textContent = msg;
  $hubStatus.className = kind ? `hub-status ${kind}` : 'hub-status';
}

function syncHubControlsFromSettings() {
  const url = (appSettings.hubUrl || '').trim();
  if (!url) {
    $setHubMode.value = 'offline';
    $hubCustomRow.hidden = true;
    $btnHubSync.disabled = true;
    setHubStatus('Offline — local libraries only');
  } else if (url === officialHubUrl) {
    $setHubMode.value = 'official';
    $hubCustomRow.hidden = true;
    $btnHubSync.disabled = false;
    setHubStatus(`Using ${officialHubUrl}`);
  } else {
    $setHubMode.value = 'custom';
    $setHubUrl.value = url;
    $hubCustomRow.hidden = false;
    $btnHubSync.disabled = false;
    setHubStatus(`Using custom Hub: ${url}`);
  }
}

async function saveAndSyncHubUrl(rawUrl: string) {
  try {
    const updated = await invoke<AppSettings>('update_settings', { patch: { hubUrl: rawUrl } });
    appSettings.hubUrl = updated.hubUrl ?? '';
    if (!appSettings.hubUrl) {
      $btnHubSync.disabled = true;
      setHubStatus('Offline — local libraries only', 'ok');
      setStatus('Switched Content Type Hub to Offline mode', 'ok');
      return;
    }
    $btnHubSync.disabled = false;
    setHubStatus('Syncing Hub catalog…');
    const count = await invoke<number>('sync_hub_registry');
    setHubStatus(`Connected — ${count} content types available`, 'ok');
    setStatus(`Synced ${count} content types from Hub`, 'ok');
    await refreshInstalledLibraries();
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    setHubStatus(`Hub error: ${msg}`, 'err');
    setStatus(`Hub sync failed: ${msg}`, 'err');
  }
}

function openSettingsDialog(initialTab: 'general' | 'libraries' = 'general') {
  $setDefaultMode.value = appSettings.defaultViewMode || 'edit';
  $setDefaultWidth.value = appSettings.editorWidth || '1240px';
  $setDefaultLang.value = appSettings.editorLanguage || 'auto';
  $setLibPolicy.value = appSettings.libraryImportPolicy || 'ask';
  $setAutoUpdates.checked = appSettings.autoCheckUpdates !== false;
  syncHubControlsFromSettings();
  setSettingsTab(initialTab);
  if (!$settingsDialog.open) {
    $settingsDialog.showModal();
  }
}

function syncExportDialogFields() {
  const isScorm = $expFormat.value === 'scorm';
  $expMasteryWrap.style.display = isScorm ? '' : 'none';
  $expEmbedWrap.style.display = isScorm ? 'none' : '';
  $expBrandColor.disabled = !$expUseBrand.checked;
}

type ExportFormat = 'scorm' | 'html' | 'htmlzip';

function openExportDialog(format: ExportFormat) {
  if (!currentDoc) return;
  $expFormat.value = format;
  const chosen = appSettings.editorLanguage || 'auto';
  const uiLang = (chosen === 'auto' ? (navigator.language || 'en').slice(0, 2) : chosen).toLowerCase();
  if (['en', 'de', 'fr', 'es'].includes(uiLang)) {
    $expLang.value = uiLang;
  }
  syncExportDialogFields();
  if (!$exportDialog.open) {
    $exportDialog.showModal();
  }
}

async function runExportFromDialog() {
  if (!currentDoc) return;
  const format = $expFormat.value as ExportFormat;
  const mastery = Math.max(0, Math.min(100, parseInt($expMastery.value, 10) || 0));
  const maxWidth = parseInt($expMaxWidth.value, 10);
  const marginX = Math.max(0, parseInt($expMarginX.value, 10) || 0);
  const marginY = Math.max(0, parseInt($expMarginY.value, 10) || 0);
  const brandColor = $expUseBrand.checked ? $expBrandColor.value : null;
  const brandFont = $expBrandFont.value.trim() || null;
  const extraCss = $expExtraCss.value.trim() || null;

  try {
    setStatus(
      format === 'scorm'
        ? 'Exporting SCORM 1.2…'
        : format === 'htmlzip'
          ? 'Exporting Standalone HTML (ZIP)…'
          : 'Exporting Standalone HTML…'
    );
    const payload = await requestEditorContent(true, true);
    const title =
      (payload.metadata as { title?: string } | null)?.title || currentDoc.title || 'h5p-export';
    const t0 = performance.now();
    const summary = await invoke<ExportSummary | null>('export_document_dialog', {
      format,
      payload,
      suggestedName: title,
      options: {
        masteryScore: mastery,
        maxWidth: Number.isFinite(maxWidth) && maxWidth > 0 ? maxWidth : 1200,
        restrictWidthAndCenter: true,
        marginX,
        marginY,
        language: $expLang.value || 'en',
        extraCss,
        brandColor,
        brandFont,
        showRights: $expShowRights.checked,
        showEmbed: $expShowEmbed.checked,
      },
    });
    if (summary) {
      setStatus(
        `Exported ${format === 'htmlzip' ? 'HTML ZIP' : format.toUpperCase()} in ${Math.round(performance.now() - t0)} ms → ${summary.outputPath}`,
        'ok'
      );
    } else {
      setStatus('Export canceled');
    }
  } catch (err) {
    setStatus(`Export failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
  } finally {
    await reportDirtyState().catch(() => undefined);
  }
}

async function init() {
  document.getElementById('btn-settings')?.addEventListener('click', () => openSettingsDialog('general'));
  document.getElementById('btn-settings-close')?.addEventListener('click', () => $settingsDialog.close());
  document.querySelectorAll<HTMLButtonElement>('#settings-dialog .tab-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      const tab = btn.dataset.tab as 'general' | 'libraries' | undefined;
      if (tab) setSettingsTab(tab);
    });
  });

  $setDefaultMode.addEventListener('change', () => {
    const mode = $setDefaultMode.value as ViewMode;
    appSettings.defaultViewMode = mode;
    void invoke('update_settings', { patch: { defaultViewMode: mode } });
    setStatus(`Default view mode set to ${mode}`, 'ok');
  });

  $setDefaultWidth.addEventListener('change', () => {
    const width = $setDefaultWidth.value;
    appSettings.editorWidth = width;
    $selWidth.value = width;
    applyCanvasWidth(width);
    void invoke('update_settings', { patch: { editorWidth: width } });
    setStatus(`Default preview width set to ${width === '100%' ? 'Full' : width}`, 'ok');
  });

  $setDefaultLang.addEventListener('change', () => {
    const lang = $setDefaultLang.value;
    appSettings.editorLanguage = lang;
    void invoke('update_settings', { patch: { editorLanguage: lang } });
    if (currentDoc) {
      reloadSessionFrames().then(
        () => setStatus(`Editor language set to ${lang}`, 'ok'),
        () => setStatus('The editor uses the new language after the document is opened again', 'err')
      );
    }
  });

  $setLibPolicy.addEventListener('change', () => {
    const policy = $setLibPolicy.value as LibraryImportPolicy;
    appSettings.libraryImportPolicy = policy;
    void invoke('update_settings', { patch: { libraryImportPolicy: policy } });
    setStatus('Library import behavior updated', 'ok');
  });

  $setAutoUpdates.addEventListener('change', () => {
    appSettings.autoCheckUpdates = $setAutoUpdates.checked;
    void invoke('update_settings', { patch: { autoCheckUpdates: $setAutoUpdates.checked } });
    setStatus(
      $setAutoUpdates.checked ? 'Automatic update checks enabled' : 'Automatic update checks disabled',
      'ok'
    );
  });

  async function runUpdateCheck(interactive: boolean) {
    try {
      if (interactive) setStatus('Checking for updates…');
      const res = await invoke<string>('check_for_updates', { interactive });
      if (interactive) {
        if (res === 'up-to-date') setStatus('H5P Studio is up to date', 'ok');
        else if (res === 'deferred') setStatus('Update postponed');
      }
    } catch (err) {
      if (interactive) {
        setStatus(`Update check failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
      }
    }
  }

  document.getElementById('btn-check-updates')?.addEventListener('click', () => {
    void runUpdateCheck(true);
  });

  $setHubMode.addEventListener('change', () => {
    const mode = $setHubMode.value;
    if (mode === 'offline') {
      $hubCustomRow.hidden = true;
      void saveAndSyncHubUrl('');
    } else if (mode === 'official') {
      $hubCustomRow.hidden = true;
      void saveAndSyncHubUrl(officialHubUrl);
    } else {
      $hubCustomRow.hidden = false;
      $btnHubSync.disabled = false;
      $setHubUrl.focus();
      setHubStatus('Enter your Catharsis Hub URL and click Sync Hub');
    }
  });

  $btnHubSync.addEventListener('click', () => {
    const mode = $setHubMode.value;
    if (mode === 'official') {
      void saveAndSyncHubUrl(officialHubUrl);
    } else if (mode === 'custom') {
      const customUrl = $setHubUrl.value.trim();
      if (!customUrl) {
        setHubStatus('Enter a valid http(s):// Hub URL first', 'err');
        return;
      }
      void saveAndSyncHubUrl(customUrl);
    }
  });

  $setHubUrl.addEventListener('keydown', (ev) => {
    if (ev.key === 'Enter') {
      ev.preventDefault();
      $btnHubSync.click();
    }
  });

  $libSearch.addEventListener('input', renderLibrariesList);
  document.getElementById('btn-lib-add')?.addEventListener('click', async () => {
    try {
      const count = await invoke<number | null>('add_libraries_from_dialog');
      if (count === null) return;
      if (count === 0) {
        setStatus('No new or newer libraries found in selected .h5p', 'ok');
      } else {
        setStatus(
          `Added/updated ${count} ${count === 1 ? 'library' : 'libraries'} into H5P Studio`,
          'ok'
        );
      }
      await refreshInstalledLibraries();
    } catch (err) {
      setStatus(`Library import failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
    }
  });

  $expFormat.addEventListener('change', syncExportDialogFields);
  $expUseBrand.addEventListener('change', syncExportDialogFields);
  document.getElementById('btn-export-cancel')?.addEventListener('click', () => $exportDialog.close());
  $exportForm.addEventListener('submit', (ev) => {
    ev.preventDefault();
    $exportDialog.close();
    void livePreview.exclusive(runExportFromDialog);
  });
  document
    .getElementById('btn-refresh-preview')
    ?.addEventListener('click', () => void syncAndRefreshPreview());
  document.getElementById('btn-reset-state')?.addEventListener('click', async () => {
    if (!currentDoc) return;
    try {
      await invoke('reset_learner_state');
      if (await syncAndRefreshPreview()) setStatus('Learner state reset');
    } catch (err) {
      setStatus(`Reset failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
    }
  });

  document.querySelectorAll<HTMLButtonElement>('.seg').forEach((btn) => {
    btn.addEventListener('click', () => {
      const m = btn.dataset.mode as ViewMode | undefined;
      if (m) void setViewMode(m);
    });
  });

  $btnToggleXapi.addEventListener('click', () => {
    const nextHidden = !$xapiPanel.hidden;
    $xapiPanel.hidden = nextHidden;
    $btnToggleXapi.classList.toggle('active', !nextHidden);
  });
  document.getElementById('btn-clear-xapi')?.addEventListener('click', () => clearXapiLog());
  document.getElementById('btn-close-xapi')?.addEventListener('click', () => {
    $xapiPanel.hidden = true;
    $btnToggleXapi.classList.remove('active');
  });

  $frameEditor.addEventListener('load', () => applyCanvasWidth($selWidth.value));
  $framePreview.addEventListener('load', () => applyCanvasWidth($selWidth.value));

  $selWidth.addEventListener('change', () => {
    appSettings.editorWidth = $selWidth.value;
    $setDefaultWidth.value = $selWidth.value;
    applyCanvasWidth($selWidth.value);
    void invoke('update_settings', { patch: { editorWidth: $selWidth.value } });
  });

  // Draggable split-view divider (24e)
  let currentSplitRatio = 0.5;
  $splitDivider.addEventListener('pointerdown', (ev) => {
    if (viewMode !== 'split') return;
    ev.preventDefault();
    $splitDivider.setPointerCapture(ev.pointerId);
    $workspace.classList.add('dragging');
  });
  $splitDivider.addEventListener('pointermove', (ev) => {
    if (!$workspace.classList.contains('dragging')) return;
    const rect = $workspace.getBoundingClientRect();
    if (rect.width <= 0) return;
    const ratio = (ev.clientX - rect.left) / rect.width;
    currentSplitRatio = applySplitRatio(ratio);
  });
  const endSplitDrag = (ev: PointerEvent) => {
    if (!$workspace.classList.contains('dragging')) return;
    $workspace.classList.remove('dragging');
    try {
      $splitDivider.releasePointerCapture(ev.pointerId);
    } catch {
      // Ignore if not captured
    }
    void invoke('update_settings', { patch: { splitRatio: currentSplitRatio } });
  };
  $splitDivider.addEventListener('pointerup', endSplitDrag);
  $splitDivider.addEventListener('pointercancel', endSplitDrag);

  const currentWin = getCurrentWindow();
  await currentWin.listen<string>('menu-action', (event) => {
    switch (event.payload) {
      case 'app_check_updates': void runUpdateCheck(true); break;
      case 'app_settings': openSettingsDialog('general'); break;
      case 'file_save': void doSave(false); break;
      case 'file_save_as': void doSave(true); break;
      case 'file_export_scorm': openExportDialog('scorm'); break;
      case 'file_export_html': openExportDialog('html'); break;
      case 'file_export_htmlzip': openExportDialog('htmlzip'); break;
      case 'view_edit': void setViewMode('edit'); break;
      case 'view_preview': void setViewMode('preview'); break;
      case 'view_split': void setViewMode('split'); break;
    }
  });

  await currentWin.listen<DocumentSummary>('document-loaded', (event) => {
    if (event.payload) {
      setStatus(`Opened ${event.payload.title}`, 'ok');
      loadSessionFrames(event.payload);
    }
  });

  await currentWin.listen<string>('open-failed', (event) => {
    setStatus(event.payload, 'err');
  });

  await currentWin.listen('close-requested', async () => {
    try {
      if (await guardUnsaved()) {
        await invoke('close_window');
      } else {
        await invoke('cancel_quit');
      }
    } catch {
      await invoke('cancel_quit');
    }
  });

  const t0 = performance.now();
  const boot = await invoke<BootstrapResponse>('bootstrap_app');
  serverUrl = boot.serverUrl;
  officialHubUrl = boot.officialHubUrl;
  if (boot.settings) {
    appSettings = {
      librarySet: boot.settings.librarySet || 'v128',
      defaultViewMode: (boot.settings.defaultViewMode as ViewMode) || 'edit',
      editorWidth: boot.settings.editorWidth || '1240px',
      editorLanguage: boot.settings.editorLanguage || 'auto',
      libraryImportPolicy: (boot.settings.libraryImportPolicy as LibraryImportPolicy) || 'ask',
      hubUrl: typeof boot.settings.hubUrl === 'string' ? boot.settings.hubUrl : officialHubUrl,
      autoCheckUpdates: boot.settings.autoCheckUpdates !== false,
      splitRatio: boot.settings.splitRatio ?? 0.5,
    };
    $selWidth.value = appSettings.editorWidth;
    applyCanvasWidth(appSettings.editorWidth);
    currentSplitRatio = applySplitRatio(appSettings.splitRatio);
    viewMode = appSettings.defaultViewMode;
    $workspace.className = `workspace mode-${viewMode}`;
    document.querySelectorAll<HTMLButtonElement>('.seg').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.mode === viewMode);
    });
  }
  const start = startStatus(boot.openError, performance.now() - t0);
  setStatus(start.msg, start.kind);
  loadSessionFrames(boot.document);

  if (currentWin.label === 'main' && appSettings.autoCheckUpdates) {
    window.setTimeout(() => {
      void runUpdateCheck(false);
    }, 3000);
  }

  // Offer crash recovery for any dirty sessions left from a prior crash
  try {
    const recoverable = await invoke<RecoverableSession[]>('list_recoverable');
    for (const item of recoverable) {
      const shouldRecover = await invoke<boolean>('confirm_recover', {
        title: item.title || 'Untitled H5P',
        sourcePath: item.sourcePath,
      });
      if (shouldRecover) {
        const reused = await invoke<DocumentSummary | null>('recover_document', { id: item.id });
        if (reused) {
          const status = recoveredStatus(reused.title, boot.openError);
          setStatus(status.msg, status.kind);
          loadSessionFrames(reused);
        }
      } else {
        await invoke('discard_recoverable', { id: item.id });
      }
    }
  } catch (err) {
    console.warn('Crash recovery check failed:', err);
  }

  let dirtyPollInFlight = false;
  window.setInterval(() => {
    if (dirtyPollInFlight || !document.hasFocus() || !currentDoc || baselineSnapshot === null) {
      return;
    }
    dirtyPollInFlight = true;
    void isDirty()
      .then((dirty) => setDirtyState(dirty))
      .catch(() => setDirtyState(true))
      .finally(() => {
        dirtyPollInFlight = false;
      });
  }, 3000);

  window.setInterval(() => {
    if (viewMode === 'split' && currentDoc) void livePreview.tick();
  }, LIVE_PREVIEW_INTERVAL_MS);

  let autosaveInFlight = false;
  window.setInterval(() => {
    if (autosaveInFlight || !currentDoc) return;
    autosaveInFlight = true;
    void isDirty()
      .then(async (dirty) => {
        if (!dirty || !currentDoc) return;
        try {
          const payload = await requestEditorContent(false, false, true);
          await invoke<DocumentSummary>('apply_preview_state', { payload });
        } catch {
          // No content type selected yet or transient editor state
        }
      })
      .finally(() => {
        autosaveInFlight = false;
      });
  }, AUTOSAVE_INTERVAL_MS);
}

void init().catch((err) => {
  setStatus(`Init error: ${err instanceof Error ? err.message : String(err)}`, 'err');
});
