import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';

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

interface BootstrapResponse {
  serverUrl: string;
  document: DocumentSummary;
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
const $selLibset = document.getElementById('sel-libset') as HTMLSelectElement;

function setStatus(msg: string, kind: '' | 'ok' | 'err' = '') {
  $statusMsg.textContent = msg;
  $statusMsg.className = `status-msg ${kind}`.trim();
}

async function updateChrome() {
  if (!currentDoc) return;
  const dot = currentDoc.dirty ? '● ' : '';
  const name = currentDoc.sourcePath
    ? currentDoc.sourcePath.split('/').pop() ?? currentDoc.title
    : currentDoc.title || 'Untitled H5P';
  $statusFile.textContent = `${dot}${currentDoc.sourcePath ?? name}`;
  $statusMeta.textContent = `${currentDoc.mainLibrary ?? 'New content'} · ${currentDoc.librarySet} (${currentDoc.libraryCount} libs)`;
  $selLibset.value = currentDoc.librarySet;
  try {
    await getCurrentWindow().setTitle(`${dot}${name} — H5P Studio`);
  } catch {
    // Ignore outside Tauri window
  }
}

function currentUiLang(): string {
  return encodeURIComponent(navigator.language || 'en');
}

function loadSessionFrames(doc: DocumentSummary) {
  currentDoc = doc;
  baselineSnapshot = null;
  baselineFailed = false;
  baselineGeneration += 1;
  const bust = Date.now();
  const lang = currentUiLang();
  $frameEditor.src = `${serverUrl}/view/editor/${doc.sessionId}?t=${bust}&lang=${lang}`;
  if (viewMode !== 'edit') {
    $framePreview.src = `${serverUrl}/view/player/${doc.sessionId}?t=${bust}&lang=${lang}`;
  } else {
    $framePreview.src = 'about:blank';
  }
  void updateChrome();
}

function setDirtyState(dirty: boolean) {
  if (!currentDoc || currentDoc.dirty === dirty) return;
  currentDoc.dirty = dirty;
  void invoke('set_dirty', { sessionId: currentDoc.sessionId, dirty });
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

function requestEditorContent(strict: boolean): Promise<SavePayload> {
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
    win.postMessage({ type: 'h5p-request-content', requestId, strict }, '*');
  });
}

async function syncAndRefreshPreview() {
  if (!currentDoc) return;
  try {
    const payload = await requestEditorContent(false);
    currentDoc = await invoke<DocumentSummary>('apply_preview_state', {
      sessionId: currentDoc.sessionId,
      payload,
    });
    void updateChrome();
  } catch {
    // Fall back to existing state if editor has no selection yet
  }
  $framePreview.src = `${serverUrl}/view/player/${currentDoc.sessionId}?t=${Date.now()}&lang=${currentUiLang()}`;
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

async function doNew() {
  if (!(await guardUnsaved())) {
    return;
  }
  try {
    const libSet = ($selLibset.value as LibrarySet) || 'v128';
    const doc = await invoke<DocumentSummary>('new_document', {
      librarySet: libSet,
      previousSessionId: currentDoc?.sessionId ?? null,
    });
    setStatus('Created new H5P document');
    loadSessionFrames(doc);
  } catch (err) {
    setStatus(`New failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
  }
}

async function doOpenDialog() {
  if (!(await guardUnsaved())) {
    return;
  }
  try {
    setStatus('Opening…');
    const libSet = ($selLibset.value as LibrarySet) || 'v128';
    const t0 = performance.now();
    const doc = await invoke<DocumentSummary | null>('open_document_dialog', {
      librarySet: libSet,
      previousSessionId: currentDoc?.sessionId ?? null,
    });
    if (doc) {
      setStatus(`Opened in ${Math.round(performance.now() - t0)} ms`, 'ok');
      loadSessionFrames(doc);
    } else {
      setStatus('Open canceled');
    }
  } catch (err) {
    setStatus(`Open failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
  }
}

async function doOpenPath(path: string) {
  if (!(await guardUnsaved())) {
    return;
  }
  try {
    setStatus('Opening…');
    const libSet = ($selLibset.value as LibrarySet) || 'v128';
    const t0 = performance.now();
    const doc = await invoke<DocumentSummary>('open_document', {
      path,
      librarySet: libSet,
      previousSessionId: currentDoc?.sessionId ?? null,
    });
    setStatus(`Opened in ${Math.round(performance.now() - t0)} ms`, 'ok');
    loadSessionFrames(doc);
  } catch (err) {
    setStatus(`Open failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
  }
}

async function doSave(forceSaveAs = false): Promise<boolean> {
  if (!currentDoc) return false;
  try {
    setStatus('Saving…');
    const payload = await requestEditorContent(true);
    const t0 = performance.now();
    let saved: DocumentSummary | null;
    if (forceSaveAs || !currentDoc.sourcePath) {
      const title =
        (payload.metadata as { title?: string } | null)?.title || currentDoc.title || 'untitled';
      saved = await invoke<DocumentSummary | null>('save_document_as_dialog', {
        sessionId: currentDoc.sessionId,
        payload,
        suggestedName: title,
      });
    } else {
      saved = await invoke<DocumentSummary>('save_document', {
        sessionId: currentDoc.sessionId,
        payload,
      });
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
  if (ev.source !== $frameEditor.contentWindow) return;
  const msg = ev.data;
  if (!msg || typeof msg !== 'object') return;
  if (msg.type === 'h5p-editor-ready') {
    $frameEditor.contentWindow?.postMessage(
      { type: 'h5p-set-width', width: $selWidth.value },
      '*'
    );
    void settleBaseline(baselineGeneration);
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

async function init() {
  document.getElementById('btn-new')?.addEventListener('click', () => void doNew());
  document.getElementById('btn-open')?.addEventListener('click', () => void doOpenDialog());
  document.getElementById('btn-save')?.addEventListener('click', () => void doSave(false));
  document.getElementById('btn-save-as')?.addEventListener('click', () => void doSave(true));
  document
    .getElementById('btn-refresh-preview')
    ?.addEventListener('click', () => void syncAndRefreshPreview());
  document.getElementById('btn-reset-state')?.addEventListener('click', async () => {
    if (!currentDoc) return;
    try {
      await invoke('reset_learner_state', { sessionId: currentDoc.sessionId });
      $framePreview.src = `${serverUrl}/view/player/${currentDoc.sessionId}?t=${Date.now()}&lang=${currentUiLang()}`;
      setStatus('Learner state reset');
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

  $selWidth.addEventListener('change', () => {
    $frameEditor.contentWindow?.postMessage(
      { type: 'h5p-set-width', width: $selWidth.value },
      '*'
    );
  });

  $selLibset.addEventListener('change', async () => {
    if (!currentDoc) return;
    const nextSet = $selLibset.value as LibrarySet;
    currentDoc = await invoke<DocumentSummary>('switch_library_set', {
      sessionId: currentDoc.sessionId,
      librarySet: nextSet,
    });
    setStatus(`Switched library layer to ${nextSet} (0 ms, zero-copy)`, 'ok');
    loadSessionFrames(currentDoc);
  });

  await listen<string>('menu-action', (event) => {
    switch (event.payload) {
      case 'file_new': void doNew(); break;
      case 'file_open': void doOpenDialog(); break;
      case 'file_save': void doSave(false); break;
      case 'file_save_as': void doSave(true); break;
      case 'view_edit': void setViewMode('edit'); break;
      case 'view_preview': void setViewMode('preview'); break;
      case 'view_split': void setViewMode('split'); break;
    }
  });

  await listen<string>('open-file-path', (event) => {
    if (event.payload) void doOpenPath(event.payload);
  });

  await listen('close-requested', async () => {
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
  setStatus(`Ready in ${Math.round(performance.now() - t0)} ms`, 'ok');
  loadSessionFrames(boot.document);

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
}

void init().catch((err) => {
  setStatus(`Init error: ${err instanceof Error ? err.message : String(err)}`, 'err');
});
