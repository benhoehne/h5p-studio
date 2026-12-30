/**
 * Keeps the preview in step with the editor in the split view.
 *
 * Many changes in the H5P editor (a new list item, a position picked on a picture, a finished
 * upload) cause no event the app could listen to, so the content itself is compared. A change is
 * shown when two looks in a row find the same content; the preview then does not reload while
 * something still changes.
 */
export class LivePreview<T> {
  private shownKey: string | null = null;
  private lastKey: string | null = null;
  private running: Promise<void> | null = null;
  private held = 0;

  private readonly read: () => Promise<T>;
  private readonly show: (content: T) => Promise<void>;

  constructor(read: () => Promise<T>, show: (content: T) => Promise<void>) {
    this.read = read;
    this.show = show;
  }

  /** The preview has been loaded with this content. */
  shown(content: T) {
    this.shownKey = JSON.stringify(content);
    this.lastKey = null;
  }

  /** Another document: its first stable content is what the preview has been loaded with. */
  reset() {
    this.shownKey = null;
    this.lastKey = null;
  }

  /** Runs `work` after a refresh in progress and without a new one meanwhile. */
  async exclusive<R>(work: () => Promise<R>): Promise<R> {
    this.held += 1;
    try {
      await this.running;
      return await work();
    } finally {
      this.held -= 1;
    }
  }

  /** Takes one look; to be called regularly. */
  tick(): Promise<void> {
    if (this.running || this.held > 0) return Promise.resolve();
    this.running = this.look().finally(() => {
      this.running = null;
    });
    return this.running;
  }

  private async look() {
    let content: T;
    try {
      content = await this.read();
    } catch {
      this.lastKey = null; // The editor is still loading, or no content type is selected.
      return;
    }
    const key = JSON.stringify(content);
    const stable = key === this.lastKey;
    this.lastKey = key;
    if (!stable || key === this.shownKey || this.held > 0) return;
    if (this.shownKey !== null) {
      try {
        await this.show(content);
      } catch (err) {
        console.warn('Could not refresh the preview:', err);
      }
    }
    this.shownKey = key;
  }
}
