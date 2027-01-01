/** The editor's state around a reading of its content (see `editor_bridge.js`). */
export interface ReadingSnapshots {
  before?: string;
  after?: string;
}

/**
 * The state to compare with after the content was read. H5P checks the whole form for that and tidies
 * it up, e.g. drops empty optional values. That is not an edit, so the baseline moves along, but only
 * if nothing was edited before.
 */
export function baselineAfterReading(
  baseline: string | null,
  { before, after }: ReadingSnapshots
): string | null {
  return baseline !== null && after !== undefined && before === baseline ? after : baseline;
}
