export interface Status {
  msg: string;
  kind: 'ok' | 'err';
}

/** The first message of a window: why its file could not be opened, if that is so. */
export function startStatus(openError: string | null | undefined, ms: number): Status {
  return openError
    ? { msg: openError, kind: 'err' }
    : { msg: `Ready in ${Math.round(ms)} ms`, kind: 'ok' };
}

/** After a recovery at start; the reason a file could not be opened stays visible. */
export function recoveredStatus(title: string, openError: string | null | undefined): Status {
  const msg = `Recovered "${title}"`;
  return openError ? { msg: `${msg}. ${openError}`, kind: 'err' } : { msg, kind: 'ok' };
}
