/** What the editor answers while no content type is selected (see `editor_bridge.js`). */
export const NO_CONTENT = 'Select a content type first';

export interface PreviewSteps<T> {
  read: () => Promise<T>;
  apply: (content: T) => Promise<void>;
  shown: (content: T) => void;
  load: () => void;
}

/**
 * Takes over the editor's content and loads the preview. If that fails, the preview is loaded with
 * the content taken over before and the reason is returned.
 */
export async function syncPreview<T>(steps: PreviewSteps<T>): Promise<string | null> {
  let problem: string | null = null;
  try {
    const content = await steps.read();
    await steps.apply(content);
    steps.shown(content);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    if (msg !== NO_CONTENT) problem = msg;
  }
  steps.load();
  return problem;
}
