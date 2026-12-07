import { invoke } from '@tauri-apps/api/core';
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

interface AppSettings {
  librarySet: LibrarySet;
  editorWidth: string;
  editorLanguage: string;
  splitRatio: number;
}

interface BootstrapResponse {
  serverUrl: string;
  document: DocumentSummary;
  settings: AppSettings;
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
const $selLang = document.getElementById('sel-lang') as HTMLSelectElement;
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
  const chosen = $selLang?.value || 'auto';
  const lang = chosen === 'auto' ? navigator.language || 'en' : chosen;
  return encodeURIComponent(lang);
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

function loadSessionFrames(doc: DocumentSummary) {
  currentDoc = doc;
  baselineSnapshot = null;
  baselineFailed = doc.dirty;
  baselineGeneration += 1;
  clearXapiLog();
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
  try {
    await invoke('new_document');
    setStatus('Opened new H5P window');
  } catch (err) {
    setStatus(`New failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
  }
}

async function doOpenDialog() {
  try {
    setStatus('Opening…');
    const opened = await invoke<boolean>('open_document_dialog');
    setStatus(opened ? 'Opened document' : 'Open canceled', opened ? 'ok' : '');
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
    $frameEditor.contentWindow?.postMessage(
      { type: 'h5p-set-width', width: $selWidth.value },
      '*'
    );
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

function syncExportDialogFields() {
  const isScorm = $expFormat.value === 'scorm';
  $expMasteryWrap.style.display = isScorm ? '' : 'none';
  $expEmbedWrap.style.display = isScorm ? 'none' : '';
  $expBrandColor.disabled = !$expUseBrand.checked;
}

function openExportDialog(defaultFormat: 'scorm' | 'html') {
  if (!currentDoc) return;
  $expFormat.value = defaultFormat;
  const uiLang = ($selLang.value === 'auto' ? (navigator.language || 'en').slice(0, 2) : $selLang.value).toLowerCase();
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
  const format = $expFormat.value as 'scorm' | 'html';
  const mastery = Math.max(0, Math.min(100, parseInt($expMastery.value, 10) || 0));
  const maxWidth = parseInt($expMaxWidth.value, 10);
  const marginX = Math.max(0, parseInt($expMarginX.value, 10) || 0);
  const marginY = Math.max(0, parseInt($expMarginY.value, 10) || 0);
  const brandColor = $expUseBrand.checked ? $expBrandColor.value : null;
  const brandFont = $expBrandFont.value.trim() || null;
  const extraCss = $expExtraCss.value.trim() || null;

  try {
    setStatus(format === 'scorm' ? 'Exporting SCORM 1.2…' : 'Exporting Standalone HTML…');
    const payload = await requestEditorContent(true);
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
        `Exported ${format.toUpperCase()} in ${Math.round(performance.now() - t0)} ms → ${summary.outputPath}`,
        'ok'
      );
    } else {
      setStatus('Export canceled');
    }
  } catch (err) {
    setStatus(`Export failed: ${err instanceof Error ? err.message : String(err)}`, 'err');
  }
}

async function init() {
  document.getElementById('btn-new')?.addEventListener('click', () => void doNew());
  document.getElementById('btn-open')?.addEventListener('click', () => void doOpenDialog());
  document.getElementById('btn-save')?.addEventListener('click', () => void doSave(false));
  document.getElementById('btn-save-as')?.addEventListener('click', () => void doSave(true));
  document.getElementById('btn-export')?.addEventListener('click', () => openExportDialog('scorm'));
  $expFormat.addEventListener('change', syncExportDialogFields);
  $expUseBrand.addEventListener('change', syncExportDialogFields);
  document.getElementById('btn-export-cancel')?.addEventListener('click', () => $exportDialog.close());
  $exportForm.addEventListener('submit', (ev) => {
    ev.preventDefault();
    $exportDialog.close();
    void runExportFromDialog();
  });
  document
    .getElementById('btn-refresh-preview')
    ?.addEventListener('click', () => void syncAndRefreshPreview());
  document.getElementById('btn-reset-state')?.addEventListener('click', async () => {
    if (!currentDoc) return;
    try {
      await invoke('reset_learner_state');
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

  $selLang.addEventListener('change', async () => {
    const lang = $selLang.value;
    void invoke('update_settings', { patch: { editorLanguage: lang } });
    if (currentDoc) {
      setStatus(`Editor language set to ${lang}`, 'ok');
      loadSessionFrames(currentDoc);
    }
  });

  $selWidth.addEventListener('change', () => {
    $frameEditor.contentWindow?.postMessage(
      { type: 'h5p-set-width', width: $selWidth.value },
      '*'
    );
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
      case 'file_save': void doSave(false); break;
      case 'file_save_as': void doSave(true); break;
      case 'file_export_scorm': openExportDialog('scorm'); break;
      case 'file_export_html': openExportDialog('html'); break;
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
  if (boot.settings) {
    $selWidth.value = boot.settings.editorWidth || '1240px';
    $selLang.value = boot.settings.editorLanguage || 'auto';
    currentSplitRatio = applySplitRatio(boot.settings.splitRatio ?? 0.5);
  }
  setStatus(`Ready in ${Math.round(performance.now() - t0)} ms`, 'ok');
  loadSessionFrames(boot.document);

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
          setStatus(`Recovered "${reused.title}"`, 'ok');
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

  let autosaveInFlight = false;
  window.setInterval(() => {
    if (autosaveInFlight || !currentDoc) return;
    autosaveInFlight = true;
    void isDirty()
      .then(async (dirty) => {
        if (!dirty || !currentDoc) return;
        try {
          const payload = await requestEditorContent(false);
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
